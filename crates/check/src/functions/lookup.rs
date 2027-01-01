//! Finds functions and methods, and records their uses.

use peak_bytecode::program::{Type, types};
use peak_ir::FunctionId;
use peak_source::{Result, Span};
use peak_syntax::ast::Module;

use crate::base::internal;
use crate::generics::scope::with_self;
use crate::state::{Checker, ImplId, Kind, Requirement};

/// A method with the type arguments known from its receiver. If it has more
/// parameters of its own, they are inferred at the call.
#[derive(Clone, Debug)]
pub(crate) struct Method {
  pub function: FunctionId,
  pub known: Vec<Type>,
}

impl<'t> Checker<'t> {
  /// The generic function or the only one with this name.
  pub(crate) fn find_function(&self, owner: Type, name: &str) -> Option<FunctionId> {
    let import = if owner == types::EMPTY { self.find_import(name) } else { None };
    let home = import.as_ref().map_or(self.module, |import| import.module);
    let name = import.as_ref().map_or(name, |import| &*import.name);
    let found = self.functions.iter().position(|function| {
      function.owner == owner
        && function.origin.is_none()
        && (owner != types::EMPTY || function.module == home)
        && &*function.name == name
    });
    found.map(|index| index as FunctionId)
  }

  pub(crate) fn find_method(&mut self, owner: Type, name: &str) -> Result<Option<Method>> {
    if self.has_kind(owner, Kind::Parameter) {
      return Ok(self.bound_method(owner, name));
    }
    let own = (0..self.next_function()).filter(|&id| *self.function(id).name == *name);
    // A file can have its own method where it does not know that an impl of
    // another one gives the same name to the type.
    let (added, own): (Vec<_>, Vec<_>) = own.partition(|&id| self.is_extension(id));
    if let Some(method) = added.into_iter().chain(own).find_map(|id| self.method_from(id, owner)) {
      return Ok(Some(method));
    }
    let layout = self.layout(owner);
    if self.is_readonly_list(owner)
      && let Some(method) = self.find_method(layout, name)?
    {
      let interface = self.function(method.function).implementation;
      let interface = interface.and_then(|id| self.implementations[id].interface);
      let usable = interface.is_none_or(|interface| !self.makes_self(interface));
      return Ok(usable.then_some(method));
    }
    // The type can inherit the method from an interface.
    for interface in 0..self.interfaces.len() {
      let Some(function) = self.find_function(self.interfaces[interface].this, name) else {
        continue;
      };
      let node = self.function(function).node.ok_or_else(|| internal("a method without a node"))?;
      if node.is_required {
        continue;
      }
      let Some(arguments) = self.find_implementation(owner, interface, false)? else { continue };
      return Ok(Some(Method { function, known: with_self(owner, &arguments) }));
    }
    Ok(None)
  }

  /// The function as a method of this type, if its impl is for it and the code
  /// being checked sees it.
  pub(crate) fn method_from(&self, function: FunctionId, owner: Type) -> Option<Method> {
    self.sees_method(function).then(|| self.matched_method(function, owner)).flatten()
  }

  pub(crate) fn matched_method(&self, function: FunctionId, owner: Type) -> Option<Method> {
    let found = self.function(function);
    // The functions without an owner are not methods.
    if found.origin.is_some() || found.owner == types::EMPTY {
      return None;
    }
    let known = match found.implementation {
      Some(id) => self.match_impl(id, owner)?,
      None if found.owner == owner => Vec::new(),
      None => return None,
    };
    Some(Method { function, known })
  }

  fn bound_method(&self, owner: Type, name: &str) -> Option<Method> {
    let list = self.parameter_bounds(owner)?;
    self.bound_lists[list].iter().find_map(|bound| {
      let interface = &self.interfaces[bound.interface];
      let function = self.find_function(interface.this, name)?;
      let count = interface.scope.len().saturating_sub(1);
      let arguments = bound.arguments.get(..count).unwrap_or(&bound.arguments);
      Some(Method { function, known: with_self(owner, arguments) })
    })
  }

  /// Writes through `this` and its aliases are part of the contract of the
  /// method. They are checked when it is captured and when it is called.
  pub(crate) fn check_receiver(&mut self, ty: Type, function: FunctionId, span: Span) -> Result<()> {
    if ty < types::FIRST_ENUM {
      return Ok(());
    }
    let tracking = self.definition(ty).tracking_receiver;
    for field in 0..self.definition(ty).frozen.len() {
      if self.definition(ty).frozen[field] {
        let name = self.function(function).name.clone();
        self.defer(Requirement::Write(function, field), span, name);
      }
    }
    if tracking {
      let user = self.active_mut().ok_or_else(|| internal("a receiver outside a method"))?;
      user.receiver_calls.push(function);
    }
    Ok(())
  }

  /// Records every function that main or a body can reach from here.
  pub(crate) fn use_function(&mut self, function: FunctionId, span: Span) {
    match self.active_mut() {
      Some(user) => user.calls.push(function),
      None => {
        let name = self.function(function).name.clone();
        let count = self.variables.len();
        self.defer(Requirement::Globals(function, count), span, name);
      }
    }
  }

  /// The type of a declared function, without the receiver if it is bound.
  pub(crate) fn signature_type(&mut self, function: FunctionId, bound: bool) -> Type {
    let found = self.function(function);
    let mut parts = Vec::with_capacity(found.parameters.len() + 1);
    for (index, &ty) in found.parameters.iter().enumerate().skip(usize::from(bound)) {
      parts.push(if index == 0 && found.receiver { self.layout(ty) } else { ty });
    }
    parts.push(found.result);
    self.function_type(&parts)
  }

  pub(crate) fn find_prelude(&mut self, name: &str) -> Option<FunctionId> {
    let prelude = Module::File(self.tree.prelude as u32);
    let outer = std::mem::replace(&mut self.module, prelude);
    let function = self.find_function(types::EMPTY, name);
    self.module = outer;
    function
  }

  /// Some type would have two methods with this name. Two impls of one
  /// interface with other arguments can repeat its methods.
  pub(crate) fn is_declared(&self, owner: Type, name: &str) -> bool {
    let inside = self.declaring;
    let declaring = inside.and_then(|id| Some((id, self.implementations[id].interface?)));
    let extension = |id: Option<ImplId>| id.is_some_and(|id| self.implementations[id].extension);
    if owner == types::EMPTY {
      return self.find_function(owner, name).is_some();
    }
    self.functions.iter().any(|function| {
      if function.origin.is_some() || &*function.name != name || !self.overlap(function.owner, owner) {
        return false;
      }
      // `check_extension` compares them with the rest.
      if function.implementation != inside && (extension(inside) || extension(function.implementation)) {
        return false;
      }
      match (declaring, self.implementation_of(function.implementation)) {
        (Some((id, interface)), Some(other)) => {
          other == id || self.implementations[other].interface != Some(interface)
        }
        _ => true,
      }
    })
  }

  /// The impl that declares a method, if the program wrote it.
  pub(crate) fn implementation_of(&self, implementation: Option<ImplId>) -> Option<ImplId> {
    implementation.filter(|&id| self.implementations[id].item.is_some())
  }
}
