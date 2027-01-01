//! Declares the impls.

use peak_bytecode::number;
use peak_bytecode::program::{Type, types};
use peak_source::{Result, Span};
use peak_syntax::ast::{Item, ItemKind, Module, Name, Script, TypeNode, TypeParameter};

use crate::base::{error, internal};
use crate::functions::declare::plain_function;
use crate::generics::bounds::same_types;
use crate::generics::instantiate::scope_with;
use crate::generics::scope::with_self;
use crate::state::{Active, Bound, Checker, GenericId, Implementation, Kind, Scope};
use crate::types::is_reserved;

/// What the head of an impl names.
struct Target {
  /// Position in `families`, if it is for every type inside.
  family: Option<usize>,
  generic: Option<GenericId>,
  ty: Type,
  /// A list, a basic type or a whole family.
  basic: bool,
}

fn parameter(name: &str) -> TypeParameter {
  let name = Name { text: name.into(), span: Span::default(), after: Span::default() };
  TypeParameter { name, bounds: Vec::new() }
}

impl<'t> Checker<'t> {
  /// Some type of this file is an argument of the interface.
  pub(crate) fn has_own_argument(&self, bound: &Bound) -> bool {
    bound.arguments.iter().any(|&argument| {
      let ty = self.layout(argument);
      self.is_named(ty)
        && self.definition(ty).kind != Kind::Parameter
        && self.definition(ty).module == self.module
    })
  }

  /// The type that the only method of the impl returns, or `EMPTY` without it.
  pub(crate) fn impl_output(&mut self, script: &'t Script, position: usize, name: &str) -> Result<Type> {
    for item in script.items.iter().skip(position + 1) {
      let ItemKind::Function(node) = &item.kind else { break };
      if node.owner.is_none() {
        break;
      }
      if &*node.name.text != name {
        continue;
      }
      let written = node.result.as_ref().ok_or_else(|| internal("a method without a result"))?;
      let result = self.annotation(written)?;
      let Some(failure) = &node.error else { return Ok(result) };
      let ty = self.value_annotation(failure)?;
      return self.standard_enum(Kind::Result, result, ty, failure.name.after);
    }
    Ok(types::EMPTY)
  }

  /// The version with unknown types of `Option`, `Result` or a list.
  pub(crate) fn declare_family(&mut self, family: usize, is_list: bool, span: Span) -> Result<()> {
    let (option, result, readonly) = (family == 0, family == 1, family == 3);
    let names = [parameter("T"), parameter("E")];
    let count = 1 + usize::from(result);
    let scope = self.declare_parameters(&Scope::default(), &names[..count])?;
    let first = scope.first().map_or(types::EMPTY, |entry| entry.ty);
    let second = scope.get(1).map_or(types::EMPTY, |entry| entry.ty);
    self.families[family].scope = Some(scope);
    let this = if is_list {
      let list = self.list_type(first, 0);
      if readonly { self.readonly_list(list) } else { list }
    } else {
      let kind = if option { Kind::Option } else { Kind::Result };
      let failure = if result { second } else { types::EMPTY };
      self.standard_enum(kind, first, failure, span)?
    };
    self.families[family].this = this;
    Ok(())
  }

  fn impl_target(&mut self, item: &'t Item) -> Result<Target> {
    let ItemKind::Impl(source) = &item.kind else { return Err(internal("not an impl")) };
    let name = &source.target;
    let text: &str = &name.text;
    let generic = self.find_generic(text);
    let has_type = source.interface.is_some();
    if self.at_cursor(name) {
      self.offer_targets(has_type);
    }
    let family = if source.is_list {
      Some(if source.is_readonly { 3 } else { 2 })
    } else if generic.is_some() || (!has_type && self.module != self.prelude()) {
      None
    } else {
      match text {
        "Option" => Some(0),
        "Result" => Some(1),
        _ => None,
      }
    };
    if let Some(group) = family {
      self.check_family_parameters(source.is_list, group, &source.generics)?;
      if self.families[group].scope.is_none() {
        self.declare_family(group, source.is_list, name.span)?;
      }
    }
    let ty = match (family, generic) {
      (Some(group), _) => self.families[group].this,
      (None, Some(generic)) => self.generics[generic].this.unwrap_or(types::EMPTY),
      (None, None) => match number::from_name(text) {
        types::EMPTY if text == "string" => types::TEXT,
        types::EMPTY if text == "bool" => types::BOOLEAN,
        types::EMPTY => self.named_type(name)?,
        basic => basic,
      },
    };
    let basic = family.is_some() || (ty != types::EMPTY && ty < types::VOID);
    Ok(Target { family, generic, ty, basic })
  }

  /// The impl works for any element, so its name cannot be the one of a type.
  fn check_family_parameters(
    &mut self,
    is_list: bool,
    family: usize,
    parameters: &'t [TypeParameter],
  ) -> Result<()> {
    for parameter in parameters {
      let name = &parameter.name;
      if is_reserved(&name.text)
        || self.named_type(name)? != types::EMPTY
        || self.find_generic(&name.text).is_some()
      {
        let example = match (is_list, family) {
          (true, _) => "T[]",
          (false, 0) => "Option<T>",
          _ => "Result<T, E>",
        };
        let message = format!("The impl is for every type inside. Write a type parameter, as in {example}");
        return Err(error(name.span, "C258", message));
      }
    }
    Ok(())
  }

  fn check_target(&self, target: &Target, name: &Name, has_type: bool, count: usize) -> Result<()> {
    let ty = target.ty;
    let named = ty >= types::FIRST_ENUM
      && self.definition(ty).name.as_ref().is_some_and(|name| !name.is_empty())
      && self.definition(ty).base.is_none()
      && !self.is_failure(ty);
    let text = &name.text;
    if !named && !(target.basic && (has_type || target.family.is_some())) {
      let message = if has_type {
        "Expected a struct, an enum, a list or a basic type after 'for'".to_string()
      } else if target.basic {
        format!("Use an interface to add methods to '{text}'")
      } else {
        "Expected a struct or an enum after 'impl'".to_string()
      };
      return Err(error(name.span, "C258", message));
    }
    let expected = match (target.family, target.generic) {
      (Some(group), _) => self.families[group].scope.as_ref().map_or(0, |scope| scope.len()),
      (None, Some(generic)) => self.generics[generic].scope.len(),
      (None, None) => 0,
    };
    if count != expected {
      let message = match expected {
        0 => format!("'{text}' has no type parameters"),
        _ => format!("Write the type parameters, as in impl {text}<T>"),
      };
      return Err(error(name.span, "C315", message));
    }
    Ok(())
  }

  /// An impl can rename the parameters of its type and add limits.
  fn impl_scope(&mut self, target: &Target, parameters: &'t [TypeParameter]) -> Result<Scope> {
    let mut scope = self.declare_parameters(&Scope::default(), parameters)?;
    if let Some(generic) = target.generic {
      let types: Vec<Type> = self.generics[generic].scope.iter().map(|entry| entry.ty).collect();
      scope = scope_with(&scope, &types);
    }
    if let Some(group) = target.family {
      let found = self.families[group].scope.iter().flat_map(|scope| scope.iter());
      let types: Vec<Type> = found.map(|entry| entry.ty).collect();
      scope = scope_with(&scope, &types);
    }
    if let Some(generic) = target.generic {
      let source = self.generics[generic].scope.clone();
      for (own, theirs) in scope.iter().zip(source.iter()) {
        let bounds = self.bound_lists[theirs.bounds].clone();
        self.bound_lists[own.bounds].extend(bounds);
      }
    }
    self.resolve_bounds(&scope, parameters)?;
    Ok(scope)
  }

  pub(crate) fn declare_impl(&mut self, script: &'t Script, position: usize) -> Result<Implementation<'t>> {
    let item: &'t Item = &script.items[position];
    let ItemKind::Impl(source) = &item.kind else { return Err(internal("not an impl")) };
    let name = &source.target;
    let target = self.impl_target(item)?;
    self.check_target(&target, name, source.interface.is_some(), source.generics.len())?;
    let scope = self.impl_scope(&target, &source.generics)?;
    let home = match target.basic {
      true => Module::Builtin,
      false => self.definition(target.ty).module,
    };
    let mut result =
      Implementation { item: Some(item), target: target.ty, scope, interface: None, arguments: Vec::new() };
    let Some(node) = &source.interface else {
      if target.family.is_none() && home != self.module {
        let message = format!("'impl' must be in the file that declares '{}'", name.text);
        return Err(error(name.span, "C258", message));
      }
      return Ok(result);
    };
    let outer = std::mem::replace(&mut self.scope, result.scope.clone());
    let bound = self.impl_bound(script, position, node, target.ty)?;
    result.interface = Some(bound.interface);
    result.arguments = bound.arguments.clone();
    self.check_impl_home(&bound, &target, home, name, node)?;
    self.check_repeated(&bound, target.ty, name, node)?;
    let wanted = self.interfaces[bound.interface].scope.clone();
    let count = wanted.len().saturating_sub(1);
    let arguments = bound.arguments.get(..count).unwrap_or(&bound.arguments);
    self.require_bounds(&wanted, &with_self(target.ty, arguments), 1, node.name.span)?;
    self.scope = outer;
    Ok(result)
  }

  /// The interface of the impl, where `Self` is its target.
  fn impl_bound(
    &mut self,
    script: &'t Script,
    position: usize,
    node: &'t TypeNode,
    target: Type,
  ) -> Result<Bound> {
    let outer = self.active;
    self.active = Some(Active::Pending(self.pending.len()));
    self.pending.push(plain_function("".into(), self.module, target));
    let mut bound = self.applied_interface(node, target, true)?;
    let count = self.interfaces[bound.interface].scope.len() - 1;
    let written = crate::types::written_arguments(node).len();
    if self.has_output(bound.interface) && written < count {
      let method = self.declared_methods(bound.interface).first();
      let method = method.ok_or_else(|| internal("an interface without methods"))?;
      let output = self.impl_output(script, position, &method.name.text)?;
      if output != types::EMPTY
        && let Some(last) = bound.arguments.get_mut(count.saturating_sub(1))
      {
        *last = output;
      }
    }
    self.pending.pop();
    self.active = outer;
    Ok(bound)
  }

  fn check_impl_home(
    &self,
    bound: &Bound,
    target: &Target,
    home: Module,
    name: &Name,
    node: &TypeNode,
  ) -> Result<()> {
    let own = self.has_own_argument(bound);
    let interface = self.interfaces[bound.interface].module;
    let wanted = &node.name.text;
    if target.basic && !own && interface != self.module {
      let message = format!("This impl must be in the file that declares '{wanted}'");
      return Err(error(name.span, "C326", message));
    }
    if home != self.module && !own && interface != self.module {
      let message = format!("This impl must be in the file that declares '{wanted}' or '{}'", name.text);
      return Err(error(name.span, "C326", message));
    }
    Ok(())
  }

  fn check_repeated(&self, bound: &Bound, target: Type, name: &Name, node: &TypeNode) -> Result<()> {
    let count = bound.arguments.len() - usize::from(self.has_output(bound.interface));
    let wanted = bound.arguments.get(..count).unwrap_or_default();
    let repeated = self.implementations.iter().any(|other| {
      other.interface == Some(bound.interface)
        && other.target == target
        && same_types(&other.arguments, wanted)
    });
    if repeated {
      let message = format!("'{}' already implements '{}'", name.text, node.name.text);
      return Err(error(name.span, "C324", message));
    }
    Ok(())
  }

  pub(crate) fn declare_impls(&mut self) -> Result<()> {
    let tree = self.tree;
    for (module, script) in tree.scripts.iter().enumerate() {
      self.module = Module::File(module as u32);
      for (position, item) in script.items.iter().enumerate() {
        if matches!(item.kind, ItemKind::Impl(_)) {
          let found = self.attempt(|checker| checker.declare_impl(script, position));
          self.implementations.extend(found);
        }
      }
    }
    self.module = Module::File(tree.scripts.len() as u32);
    self.impls_ready = true;
    let outer = self.scope.clone();
    for index in 0..self.bound_checks.len() {
      let check = self.bound_checks[index].clone();
      self.scope = check.scope;
      self
        .attempt(|checker| checker.require_bounds(&check.wanted, &check.arguments, check.first, check.span));
    }
    self.scope = outer;
    Ok(())
  }
}
