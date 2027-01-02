//! Declares the signatures of the functions.

use peak_bytecode::program::{Type, types};
use peak_ir::FunctionId;
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{ItemKind, Module, Name, Script, Text};

use crate::base::{error, internal};
use crate::state::{Active, Build, Checker, Function, ImplId, Kind, Node, Scope};
use crate::variables::binding;

/// A function written by a program, before its signature.
pub(crate) fn plain_function<'t>(name: Text, module: Module, owner: Type) -> Function<'t> {
  Function {
    name,
    node: None,
    origin: None,
    scope: Scope::default(),
    is_abstract: false,
    module,
    position: 0,
    result: types::EMPTY,
    owner,
    implementation: None,
    defaults: Vec::new(),
    contract: None,
    references: [types::EMPTY; 2],
    writes: Vec::new(),
    writes_in: None,
    fresh_result: false,
    receiver: false,
    restricted: false,
    fallible: false,
    is_async: false,
    generator: None,
    parameters: Vec::new(),
    body: Vec::new(),
    calls: Vec::new(),
    receiver_calls: Vec::new(),
    fresh_calls: Vec::new(),
    converts: false,
    uses_shared: false,
    stores_reference: false,
    needs: None,
    build: Build::Written,
    is_damaged: false,
    span: Default::default(),
    outer: None,
    first_slot: 0,
  }
}

impl<'t> Checker<'t> {
  pub(crate) fn declare_function(
    &mut self,
    node: Node<'t>,
    owner: Type,
    position: usize,
    scope: Scope,
    origin: Option<FunctionId>,
  ) -> Result<()> {
    let name = &node.name;
    self.check_function_name(name, owner, origin)?;
    let outer = self.active;
    let outer_scope = std::mem::replace(&mut self.scope, scope.clone());
    let mut function = plain_function(name.text.clone(), self.module, owner);
    function.node = Some(node);
    function.position = position;
    function.restricted = node.is_private;
    function.receiver = owner != types::EMPTY && !node.is_static;
    function.origin = origin;
    function.is_abstract = scope.iter().any(|entry| self.is_abstract(entry.ty));
    function.scope = scope;
    // Nobody knows what the method of an unknown type does.
    function.uses_shared = node.is_required;
    function.stores_reference = node.is_required;
    let tracked = self.is_struct(owner) || self.is_list(owner);
    let fields = if tracked { self.members(owner).len() } else { 0 };
    function.writes = vec![false; fields];
    self.active = Some(Active::Pending(self.pending.len()));
    self.pending.push(function);
    self.declare_signature(node, owner)?;
    let function = self.pending.pop().ok_or_else(|| internal("a lost function"))?;
    if node.is_native {
      self.check_native(&function)?;
    }
    self.add_function(function);
    self.active = outer;
    self.scope = outer_scope;
    Ok(())
  }

  fn check_function_name(&self, name: &Name, owner: Type, origin: Option<FunctionId>) -> Result<()> {
    if owner == types::EMPTY {
      self.reject_imported(name)?;
    }
    if origin.is_none() && self.is_declared(owner, &name.text) {
      return Err(error(name.span, "C220", format!("Duplicate function '{}'", name.text)));
    }
    if owner != types::EMPTY && self.find_member(owner, &name.text).is_some() {
      let what = if self.is_enum(owner) { "variant" } else { "field" };
      let message = format!("Method '{}' conflicts with a {what}", name.text);
      return Err(error(name.span, "C257", message));
    }
    Ok(())
  }

  /// The parameters and the result of the pending function.
  fn declare_signature(&mut self, node: Node<'t>, owner: Type) -> Result<()> {
    let name = &node.name.text;
    let has_this = node.parameters.first().is_some_and(|first| &*first.name.text == "this");
    let receiver = owner != types::EMPTY && !node.is_static;
    if receiver && !has_this {
      let message = format!("Expected 'this' first in '{name}' or declare 'static fn'");
      return Err(error(node.first, "C264", message));
    }
    if owner != types::EMPTY && node.is_static && has_this {
      return Err(error(node.first, "C265", "A static function cannot receive 'this'"));
    }
    // What a readonly interface compares with can be readonly too.
    let readonly_self = self.is_twin_method(owner);
    for (index, parameter) in node.parameters.iter().enumerate() {
      let written = &parameter.name;
      if index == 255 {
        return Err(error(written.span, "C221", "Too many parameters"));
      }
      let repeated = &*written.text != "this"
        && node.parameters[..index].iter().any(|other| other.name.text == written.text);
      if repeated {
        let message = format!("Duplicate variable '{}'", written.text);
        return Err(error(written.span, "C206", message));
      }
      let ty = if index == 0 && receiver {
        // Preserve the origin of inferred aliases while checking the body.
        match (self.is_struct(owner) || self.is_list(owner)) && !self.is_readonly(owner) {
          true => self.intern_view(owner, &[], true),
          false => owner,
        }
      } else {
        // The place where a decorator was put.
        if !(index == 0 && owner == types::EMPTY && name.starts_with('@')) {
          binding(written)?;
        }
        let node = parameter.ty.as_ref().ok_or_else(|| internal("a parameter without a type"))?;
        let ty = self.value_annotation(node)?;
        if readonly_self && ty == self.layout(owner) { owner } else { ty }
      };
      self.active_mut().ok_or_else(|| internal("a lost function"))?.parameters.push(ty);
    }
    self.declare_result(node)
  }

  /// The pending function is for the readonly version of an impl of an
  /// interface.
  fn is_twin_method(&self, owner: Type) -> bool {
    let origin = self.active().and_then(|function| function.origin);
    let id = match origin {
      Some(origin) => self.function(origin).implementation,
      None => self.declaring,
    };
    let twin =
      id.is_some_and(|id| self.implementations[id].is_twin && self.implementations[id].interface.is_some());
    twin && self.is_readonly(owner)
  }

  fn declare_result(&mut self, node: Node<'t>) -> Result<()> {
    let written = node.yields.as_ref().or(node.result.as_ref());
    let written = written.ok_or_else(|| internal("a function without a result"))?;
    let mut result = match node.is_generator {
      true => self.value_annotation(written)?,
      false => self.annotation(written)?,
    };
    let mut fresh = self.is_struct(result) && !node.is_required;
    if let Some(failure) = &node.error {
      fresh = false;
      let ty = self.value_annotation(failure)?;
      result = self.standard_enum(Kind::Result, result, ty, failure.name.after)?;
    }
    if node.is_generator {
      let mut arguments = vec![result];
      let mut name = String::from(if node.is_async { "AsyncGenerator" } else { "Generator" });
      if let Some(output) = &node.result {
        arguments.push(self.value_annotation(output)?);
        name.push_str("Output");
      }
      result = self.prelude_type(&name, &arguments, written.name.span)?;
    } else if node.is_async {
      result = self.task_type(result);
    }
    let function = self.active_mut().ok_or_else(|| internal("a lost function"))?;
    function.is_async = node.is_async && !node.is_generator;
    function.generator = node.is_generator.then_some(node.is_async);
    function.result = result;
    function.fresh_result = fresh && !node.is_async && !node.is_generator;
    function.fallible = node.error.is_some();
    Ok(())
  }

  pub(crate) fn declare_method(
    &mut self,
    node: Node<'t>,
    owner: Type,
    position: usize,
    outer: &Scope,
  ) -> Result<()> {
    let parameters = self.declare_parameters(outer, &node.generics)?;
    self.resolve_bounds(&parameters, &node.generics)?;
    self.declare_function(node, owner, position, parameters, None)
  }

  /// A default value is a function next to the one that uses it, so it sees
  /// the names of that file and not the ones of the call.
  pub(crate) fn declare_defaults(&mut self, function: FunctionId) -> Result<()> {
    let found = self.function(function);
    let node = found.node.ok_or_else(|| internal("a function without a node"))?;
    if node.parameters.last().is_none_or(|last| last.fallback.is_none()) {
      return Ok(());
    }
    let (owner, position) = (found.owner, found.position);
    let (scope, implementation) = (found.scope.clone(), found.implementation);
    let mut defaults = vec![None; node.parameters.len()];
    for (slot, parameter) in defaults.iter_mut().zip(&node.parameters) {
      let Some(fallback) = &parameter.fallback else { continue };
      let id = self.next_function();
      self.declare_function(fallback, owner, position, scope.clone(), None)?;
      self.function_mut(id).implementation = implementation;
      *slot = Some(id);
    }
    self.function_mut(function).defaults = defaults;
    Ok(())
  }

  /// The values of a decorator are constants that every thread can read. `span`
  /// is where the program uses a version of it.
  pub(crate) fn check_decorator(&self, node: Node<'t>, span: Option<Span>) -> Result<()> {
    if !node.name.text.starts_with('@') || node.name.text.contains('.') {
      return Ok(());
    }
    let Some(function) = self.functions.last() else { return Ok(()) };
    let Some(found) = self.changeable(function.result, &mut Vec::new()) else { return Ok(()) };
    let message = format!(
      "A decorator gives a value that never changes, but '{}' can. Use a record, a readonly list or a \
       readonly fn",
      clip(&self.type_text(found), 80)
    );
    let written = node.result.as_ref().map_or(node.first, |result| result.name.span);
    Err(error(span.unwrap_or(written), "C366", message))
  }

  pub(crate) fn declare_functions(&mut self, script: &'t Script) -> Result<()> {
    let mut current = Vec::new();
    let mut replaced = false;
    for (position, item) in script.items.iter().enumerate() {
      match &item.kind {
        ItemKind::Impl(source) => {
          let written =
            |id: &ImplId| self.implementations[*id].item.is_some_and(|other| std::ptr::eq(other, item));
          current = (0..self.implementations.len()).filter(written).collect();
          replaced = current.is_empty() && source.is_default;
          if current.is_empty() && !replaced {
            return Err(internal("an impl that was not declared"));
          }
        }
        ItemKind::Interface { name, methods, .. } => {
          self.declaring = None;
          let interface = self.find_interface(&name.text);
          let interface = interface.ok_or_else(|| internal("an interface that was not declared"))?;
          let found = &self.interfaces[interface];
          let (this, scope) = (found.this, found.scope.clone());
          for method in methods {
            self
              .declare_named(&method.name, |checker| checker.declare_method(method, this, position, &scope));
          }
        }
        ItemKind::Function(node) if replaced && node.owner.is_some() => {}
        ItemKind::Function(node) => {
          // The readonly version of an impl only has what needs a receiver.
          let count = if node.owner.is_some() && !node.is_static { current.len() } else { 1 };
          for index in 0..count {
            let implementation = current.get(index).copied().filter(|_| node.owner.is_some());
            self.declaring = implementation;
            self.declare_named(&node.name, |checker| {
              checker.declare_item_function(node, position, implementation)?;
              checker.check_decorator(node, None)
            });
          }
        }
        _ => {}
      }
    }
    self.declaring = None;
    Ok(())
  }

  /// If it fails, the program cannot use the name without failing too.
  fn declare_named(&mut self, name: &Name, declare: impl FnOnce(&mut Self) -> Result<()>) {
    if self.attempt(declare).is_none() {
      self.problems.names.push(name.text.clone());
    }
  }

  fn declare_item_function(
    &mut self,
    node: Node<'t>,
    position: usize,
    implementation: Option<usize>,
  ) -> Result<()> {
    let (owner, scope, implementation) = match node.owner {
      Some(_) => {
        let id = implementation.ok_or_else(|| internal("a method without an impl"))?;
        let found = &self.implementations[id];
        (found.target, found.scope.clone(), Some(id))
      }
      None => (types::EMPTY, Scope::default(), None),
    };
    self.declare_method(node, owner, position, &scope)?;
    let id = self.next_function() - 1;
    if implementation.is_some() {
      self.function_mut(id).implementation = implementation;
    }
    self.declare_defaults(id)
  }
}
