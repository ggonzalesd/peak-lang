//! Which fresh record each variable holds, and who can move it.

use crate::base::error;
use crate::recovery::consequence;
use crate::state::{Checker, GroupId, Invalid, Ownership};
use peak_bytecode::program::types;
use peak_ir::{FunctionId, VariableId};
use peak_source::{Result, Span};

impl<'t> Checker<'t> {
  pub(crate) fn require_live(&self, local: usize, span: Span) -> Result<()> {
    let local = &self.locals[local];
    match local.invalid {
      Some(Invalid::Unknown) => Err(consequence()),
      Some(_) if self.is_damaged() => Err(consequence()),
      Some(Invalid::Moved) => Err(error(span, "C275", format!("Use of moved variable '{}'", local.name))),
      Some(Invalid::LiveAlias) => {
        Err(error(span, "C276", format!("Alias '{}' is still used after move", local.name)))
      }
      None => Ok(()),
    }
  }

  /// Fails without a message if the declaration of a global variable failed.
  pub(crate) fn require_known(&self, variable: VariableId) -> Result<()> {
    let unknown = self.variables[variable as usize].ty == types::EMPTY;
    if unknown { Err(consequence()) } else { Ok(()) }
  }

  pub(crate) fn escape(&mut self, group: GroupId) {
    if group != 0 {
      self.groups[group].escaped = true;
    }
  }

  pub(crate) fn new_group(&mut self, producer: Option<FunctionId>) -> GroupId {
    self.groups.push(Ownership { producer, ..Ownership::default() });
    self.groups.len() - 1
  }

  /// A variable receives the record.
  pub(crate) fn own(&mut self, group: GroupId, holder: Option<VariableId>) {
    if group == 0 {
      return;
    }
    let depth = self.loops.len();
    let owner = &mut self.groups[group];
    if !owner.owned {
      owner.loop_depth = depth;
    }
    owner.owned = true;
    if let Some(holder) = holder {
      owner.holders.push(holder);
    }
  }
}
