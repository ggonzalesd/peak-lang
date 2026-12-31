//! Which fresh record each variable holds, and who can move it.

use crate::base::missing;
use crate::state::{Checker, GroupId};
use peak_ir::{FunctionId, VariableId};
use peak_source::{Result, Span};

impl<'t> Checker<'t> {
  pub(crate) fn require_live(&self, local: usize, span: Span) -> Result<()> {
    Err(missing("require_live"))
  }

  pub(crate) fn escape(&mut self, group: GroupId) {}

  pub(crate) fn new_group(&mut self, producer: Option<FunctionId>) -> GroupId {
    0
  }

  /// A variable receives the record.
  pub(crate) fn own(&mut self, group: GroupId, holder: Option<VariableId>) {}
}
