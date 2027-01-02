//! Type parameters and the interfaces that they have to implement.

use std::rc::Rc;

use peak_bytecode::program::{Type, types};
use peak_source::Result;
use peak_syntax::ast::{Name, TypeNode, TypeParameter};

use crate::base::error;
use crate::state::{Bound, BoundsId, Checker, Kind, Scope, ScopeEntry};
use crate::types::{is_reserved, written_arguments};

impl<'t> Checker<'t> {
  /// The parameters of `outer` and then the new ones.
  pub(crate) fn declare_parameters(&mut self, outer: &Scope, parameters: &[TypeParameter]) -> Result<Scope> {
    if parameters.is_empty() {
      return Ok(outer.clone());
    }
    let mut result: Vec<ScopeEntry> = outer.to_vec();
    for parameter in parameters {
      let name = &parameter.name;
      if is_reserved(&name.text) {
        return Err(error(name.span, "C317", format!("'{}' already names a type", name.text)));
      }
      if result.iter().any(|entry| entry.name == name.text) {
        return Err(error(name.span, "C317", format!("Duplicate type parameter '{}'", name.text)));
      }
      let ty = self.opaque_type(name.text.clone());
      self.definition_mut(ty).is_pack = parameter.is_pack;
      let bounds = self.bound_lists.len();
      self.bound_lists.push(Vec::new());
      result.push(ScopeEntry {
        name: name.text.clone(),
        declared: name.span,
        ty,
        is_readonly: parameter.is_readonly,
        is_pack: parameter.is_pack,
        bounds,
      });
    }
    Ok(Rc::new(result))
  }

  /// A parameter with the name of a type would hide it: `impl<User> Box<User>`
  /// looks like an impl for the users.
  fn reject_type_name(&self, name: &Name) -> Result<()> {
    match self.is_type_name(&name.text) {
      true => Err(error(name.span, "C317", format!("'{}' already names a type", name.text))),
      false => Ok(()),
    }
  }

  /// `Add` means `Add<Self, Self>` as a limit. An impl gets `Output` from its
  /// method.
  pub(crate) fn applied_interface(&mut self, node: &'t TypeNode, this: Type, is_impl: bool) -> Result<Bound> {
    let name = &node.name;
    let text = &name.text;
    let Some(interface) = self.find_interface(text) else {
      if self.at_cursor(name) {
        self.offer_interfaces();
      }
      return Err(error(name.span, "C325", format!("'{text}' is not an interface")));
    };
    self.note_type(name);
    let count = self.interfaces[interface].scope.len() - 1;
    let output = self.has_output(interface);
    let iterable = self.is_standard(interface, "Iterable");
    let other = self.interfaces[interface].scope.get(1).is_some_and(|entry| &*entry.name == "Other");
    let needed = if output && (count == 1 || other) {
      0
    } else if output && (is_impl || iterable) {
      count.saturating_sub(1)
    } else {
      count
    };
    let written = written_arguments(node);
    if written.len() > count || written.len() < needed {
      if count == 0 {
        return Err(error(name.span, "C315", format!("'{text}' has no type parameters")));
      }
      let wanted = if needed > 0 { needed } else { count };
      let (plural, more) = if wanted == 1 { ("", "") } else { ("s", ", ...") };
      let message = format!("'{text}' needs {wanted} type argument{plural}, as in {text}<int{more}>");
      return Err(error(name.span, "C315", message));
    }
    let mut arguments = Vec::with_capacity(count);
    for index in 0..count {
      arguments.push(match written.get(index) {
        Some(argument) => self.value_annotation(argument)?,
        None if iterable => types::EMPTY,
        None => this,
      });
    }
    Ok(Bound { interface, arguments })
  }

  /// Adds the limits of the last parameters of the scope. The limits can
  /// mention any parameter, so this runs after all the names.
  pub(crate) fn resolve_bounds(&mut self, target: &Scope, parameters: &'t [TypeParameter]) -> Result<()> {
    let outer = std::mem::replace(&mut self.scope, target.clone());
    let own = &target[target.len().saturating_sub(parameters.len())..];
    for (parameter, entry) in parameters.iter().zip(own) {
      self.reject_type_name(&parameter.name)?;
      for node in &parameter.bounds {
        let bound = self.applied_interface(node, entry.ty, false)?;
        self.bound_lists[entry.bounds].push(bound);
      }
    }
    self.scope = outer;
    Ok(())
  }

  /// Position in `families` for an Option, a Result, a list, a readonly list or a
  /// Task.
  pub(crate) fn family(&self, ty: Type) -> Option<usize> {
    match self.kind(ty) {
      Some(Kind::Option) => Some(0),
      Some(Kind::Result) => Some(1),
      Some(Kind::List) => Some(if self.is_readonly_list(ty) { 3 } else { 2 }),
      Some(Kind::Task) => Some(4),
      _ => None,
    }
  }

  pub(crate) fn parameter_bounds(&self, ty: Type) -> Option<BoundsId> {
    self.scope.iter().find(|entry| entry.ty == ty).map(|entry| entry.bounds)
  }
}

pub(crate) fn with_self(owner: Type, arguments: &[Type]) -> Vec<Type> {
  let mut result = vec![owner];
  result.extend_from_slice(arguments);
  result
}
