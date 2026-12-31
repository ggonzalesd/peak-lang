//! Turns the types that a program writes into type numbers.

use crate::base::missing;
use crate::state::{Checker, GenericId};
use peak_bytecode::program::Type;
use peak_source::Result;
use peak_syntax::ast::{Name, TypeKind, TypeNode};

impl<'t> Checker<'t> {
  /// A type that has values.
  pub(crate) fn value_annotation(&mut self, node: &'t TypeNode) -> Result<Type> {
    Err(missing("value_annotation"))
  }

  pub(crate) fn applied_type(
    &mut self,
    generic: GenericId,
    name: &Name,
    arguments: &'t [TypeNode],
  ) -> Result<Type> {
    Err(missing("applied_type"))
  }

  pub(crate) fn annotation(&mut self, node: &'t TypeNode) -> Result<Type> {
    Err(missing("annotation"))
  }
}

/// The type arguments after a name.
pub(crate) fn written_arguments<'t>(node: &'t TypeNode) -> &'t [TypeNode] {
  match &node.kind {
    TypeKind::Name { arguments } => arguments,
    _ => &[],
  }
}
