//! Versions of generic types and functions for some type arguments.

use crate::base::missing;
use crate::state::{Checker, GenericId};
use peak_bytecode::program::Type;
use peak_ir::FunctionId;
use peak_source::{Result, Span};

impl<'t> Checker<'t> {
  pub(crate) fn instantiate_alias(&mut self, generic: GenericId) -> Result<Type> {
    Err(missing("instantiate_alias"))
  }

  /// `unknown` if the arguments are the parameters of the type itself.
  pub(crate) fn instantiate_type(
    &mut self,
    generic: GenericId,
    arguments: &[Type],
    span: Span,
    unknown: bool,
  ) -> Result<Type> {
    Err(missing("instantiate_type"))
  }

  pub(crate) fn instantiate_function(
    &mut self,
    origin: FunctionId,
    arguments: &[Type],
    span: Span,
  ) -> Result<FunctionId> {
    Err(missing("instantiate_function"))
  }
}
