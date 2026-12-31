//! How deep types can nest.

use crate::base::missing;
use crate::state::Checker;
use peak_bytecode::program::Type;
use peak_source::{Result, Span};

impl<'t> Checker<'t> {
  /// Tags that a value needs, or zero if it cannot be represented on its own.
  pub(crate) fn enum_depth(&mut self, ty: Type) -> u32 {
    0
  }

  pub(crate) fn check_nesting(&self, name: &str, arguments: &[Type], span: Span) -> Result<()> {
    Err(missing("check_nesting"))
  }

  pub(crate) fn check_finite_types(&mut self) -> Result<()> {
    Err(missing("check_finite_types"))
  }
}
