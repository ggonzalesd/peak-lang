//! Assignments to the positions of a value.

use crate::base::missing;
use crate::calls::overload::Choice;
use crate::state::Checker;
use crate::statements::assign::Assignment;
use peak_bytecode::program::Type;
use peak_source::Result;

impl<'t> Checker<'t> {
  /// Writes with `IndexSet`.
  pub(crate) fn assign_key(&mut self, node: Assignment<'t>, owner: Type, choices: &[Choice]) -> Result<()> {
    Err(missing("assign_key"))
  }

  pub(crate) fn assign_index(&mut self, node: Assignment<'t>) -> Result<()> {
    Err(missing("assign_index"))
  }
}
