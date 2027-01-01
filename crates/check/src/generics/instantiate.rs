//! Versions of generic types and functions for some type arguments.

use std::rc::Rc;

use peak_bytecode::program::{Type, types};
use peak_ir::FunctionId;
use peak_source::{Result, Span};
use peak_syntax::ast::{Item, ItemKind};

use crate::base::{error, internal};
use crate::state::{Checker, GenericId, Kind, Scope};
use crate::types::item_name;

/// The scope with other types for its parameters.
pub(crate) fn scope_with(scope: &Scope, types: &[Type]) -> Scope {
  let mut entries = scope.to_vec();
  for (entry, &ty) in entries.iter_mut().zip(types) {
    entry.ty = ty;
  }
  Rc::new(entries)
}

impl<'t> Checker<'t> {
  pub(crate) fn instantiate_alias(&mut self, generic: GenericId) -> Result<Type> {
    let item: &'t Item = self.generics[generic].item;
    let ItemKind::Alias { name, target, .. } = &item.kind else {
      return Err(internal("an alias that is not one"));
    };
    if self.generics[generic].resolving {
      return Err(error(name.span, "C287", format!("Type '{}' refers to itself", name.text)));
    }
    self.generics[generic].resolving = true;
    let ty = self.value_annotation(target)?;
    self.generics[generic].resolving = false;
    Ok(ty)
  }

  /// `unknown` if the arguments are the parameters of the type itself.
  pub(crate) fn instantiate_type(
    &mut self,
    generic: GenericId,
    arguments: &[Type],
    span: Span,
    unknown: bool,
  ) -> Result<Type> {
    let item: &'t Item = self.generics[generic].item;
    let count = self.generics[generic].scope.len();
    let arguments = arguments.get(..count).ok_or_else(|| internal("too few type arguments"))?;
    let found = self.types.iter().position(|definition| {
      definition.generic == Some(generic) && definition.base.is_none() && definition.arguments == arguments
    });
    if let Some(index) = found {
      return Ok(types::FIRST_ENUM + index as Type);
    }
    let name = item_name(item).ok_or_else(|| internal("a generic type without a name"))?;
    self.check_nesting(&name.text, arguments, span)?;
    let scope = scope_with(&self.generics[generic].scope, arguments);
    let outer = std::mem::replace(&mut self.scope, scope);
    let outer_module = std::mem::replace(&mut self.module, self.generics[generic].module);
    let first = self.types.len();
    // The checks on the type itself already cover its versions.
    let version = u32::from(!unknown);
    self.instantiating += version;
    let ty = match &item.kind {
      ItemKind::Type(definition) => {
        let mut value = self.declare_members(definition)?;
        value.generic = Some(generic);
        value.arguments = arguments.to_vec();
        for &argument in arguments {
          value.is_abstract |= self.is_abstract(argument);
          if self.nesting(argument) >= value.nesting {
            value.nesting = self.nesting(argument) + 1;
          }
        }
        let ty = self.register_type(value);
        self.define_type(definition, ty)?;
        if definition.is_record {
          self.unproved.push((ty, span));
        }
        ty
      }
      _ => self.instantiate_alias(generic)?,
    };
    self.instantiating -= version;
    self.scope = outer;
    self.module = outer_module;
    self.check_new_depths(first, span)?;
    self.prove_records()?;
    Ok(ty)
  }

  /// Tags depend on every member, so they are counted after the outermost
  /// type: first the enums and then the standard ones.
  fn check_new_depths(&mut self, first: usize, span: Span) -> Result<()> {
    if !self.types_ready || self.instantiating != 0 {
      return Ok(());
    }
    for standard in [false, true] {
      let mut index = first;
      while index < self.types.len() {
        let wanted = match self.types[index].kind {
          Kind::Option | Kind::Result => standard,
          Kind::Enum => !standard,
          _ => false,
        };
        if wanted && self.enum_depth(types::FIRST_ENUM + index as Type) == 0 {
          return Err(error(span, "C238", "Enum nesting limit exceeded"));
        }
        index += 1;
      }
    }
    Ok(())
  }

  pub(crate) fn instantiate_function(
    &mut self,
    origin: FunctionId,
    arguments: &[Type],
    span: Span,
  ) -> Result<FunctionId> {
    let function = self.function(origin);
    let (name, scope) = (function.name.clone(), function.scope.clone());
    let (owner, position, module, node) = (function.owner, function.position, function.module, function.node);
    let arguments = arguments.get(..scope.len()).ok_or_else(|| internal("too few type arguments"))?;
    self.check_sync_call(origin, arguments, span)?;
    let found = (0..self.next_function()).find(|&index| {
      self.origin_of(index) == origin
        && self.function(index).scope.iter().map(|entry| entry.ty).eq(arguments.iter().copied())
    });
    if let Some(index) = found {
      return Ok(index);
    }
    self.check_nesting(&name, arguments, span)?;
    let version = scope_with(&scope, arguments);
    let mut owner = owner;
    if self.has_kind(owner, Kind::Parameter) {
      owner = *arguments.first().ok_or_else(|| internal("a method of a parameter without one"))?;
    } else if self.family(owner).is_some() {
      owner = self.replace(&scope, arguments, owner, span)?;
    } else if owner >= types::FIRST_ENUM
      && let Some(generic) = self.definition(owner).generic
    {
      owner = self.instantiate_type(generic, arguments, span, false)?;
    }
    let node = node.ok_or_else(|| internal("a generic function without a declaration"))?;
    let outer = std::mem::replace(&mut self.module, module);
    self.declare_function(node, owner, position, version, Some(origin))?;
    self.module = outer;
    Ok(self.next_function() - 1)
  }
}
