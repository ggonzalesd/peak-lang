//! Checks that type arguments implement what their parameters ask for.

use crate::base::missing;
use crate::state::{Bound, Checker, InterfaceId, Scope};
use peak_bytecode::program::Type;
use peak_source::{Result, Span};

impl<'t> Checker<'t> {
  /// The first limit that the arguments do not meet, and its parameter.
  pub(crate) fn unmet_bound(
    &mut self,
    wanted: &Scope,
    arguments: &[Type],
    first: usize,
    span: Span,
  ) -> Result<Option<(usize, Bound)>> {
    Err(missing("unmet_bound"))
  }

  pub(crate) fn derive_hint(&self, ty: Type, interface: InterfaceId) -> &'static str {
    ""
  }

  /// Always fails.
  pub(crate) fn reject_hash(&mut self, ty: Type, span: Span) -> Result<()> {
    Err(missing("reject_hash"))
  }

  pub(crate) fn require_bounds(
    &mut self,
    wanted: &Scope,
    arguments: &[Type],
    first: usize,
    span: Span,
  ) -> Result<()> {
    Err(missing("require_bounds"))
  }
}

/// A limit can leave an argument open with `EMPTY`.
pub(crate) fn same_types(actual: &[Type], wanted: &[Type]) -> bool {
  false
}
