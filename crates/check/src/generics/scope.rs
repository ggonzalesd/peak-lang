//! Type parameters and the interfaces that they have to implement.

use crate::base::missing;
use crate::state::{Bound, BoundsId, Checker, Scope};
use peak_bytecode::program::Type;
use peak_source::Result;
use peak_syntax::ast::{TypeNode, TypeParameter};

impl<'t> Checker<'t> {
  /// The parameters of `outer` and then the new ones.
  pub(crate) fn declare_parameters(&mut self, outer: &Scope, parameters: &[TypeParameter]) -> Result<Scope> {
    Err(missing("declare_parameters"))
  }

  pub(crate) fn applied_interface(&mut self, node: &'t TypeNode, this: Type, is_impl: bool) -> Result<Bound> {
    Err(missing("applied_interface"))
  }

  /// Adds the limits of the last parameters of the scope.
  pub(crate) fn resolve_bounds(&mut self, target: &Scope, parameters: &'t [TypeParameter]) -> Result<()> {
    Err(missing("resolve_bounds"))
  }

  /// Position in `families` for an Option, a Result or a list.
  pub(crate) fn family(&self, ty: Type) -> Option<usize> {
    None
  }

  /// The type arguments and the type that has the methods.
  pub(crate) fn type_arguments(&self, ty: Type) -> (Vec<Type>, Type) {
    (Vec::new(), ty)
  }

  pub(crate) fn parameter_bounds(&self, ty: Type) -> Option<BoundsId> {
    None
  }
}

pub(crate) fn with_self(owner: Type, arguments: &[Type]) -> Vec<Type> {
  Vec::new()
}
