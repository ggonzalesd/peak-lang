//! Locals, globals and captured variables.

use crate::base::missing;
use crate::state::{Checker, Local};
use peak_bytecode::program::Type;
use peak_ir::{Slot, VariableId};
use peak_source::{Result, Span};
use peak_syntax::ast::Name;

impl<'t> Checker<'t> {
  /// Position in `locals`.
  pub(crate) fn find_local(&self, name: &str) -> Option<usize> {
    None
  }

  pub(crate) fn find_global(&self, name: &str) -> Option<VariableId> {
    None
  }

  pub(crate) fn use_global(&mut self, variable: VariableId) {}

  /// The first local of the current function.
  pub(crate) fn first_local(&self) -> usize {
    0
  }

  pub(crate) fn add_local(&mut self, local: Local) -> Slot {
    0
  }

  /// The field of a variable of the code around an anonymous function.
  pub(crate) fn capture(&mut self, frame: usize, local: usize) -> u32 {
    0
  }

  pub(crate) fn is_captured(&self, local: usize) -> bool {
    false
  }

  pub(crate) fn read_local(&mut self, local: usize, unopened: bool, span: Span) -> Result<()> {
    Err(missing("read_local"))
  }

  /// Stores the top of the stack in a new hidden variable.
  pub(crate) fn store_hidden(&mut self, ty: Type, span: Span) -> Slot {
    0
  }

  pub(crate) fn read_slot(&mut self, ty: Type, slot: Slot, span: Span) {}
}

pub(crate) fn binding(name: &Name) -> Result<Local> {
  Err(missing("binding"))
}

/// A variable that cannot be reassigned.
pub(crate) fn fixed_binding(name: &Name, reason: &'static str) -> Result<Local> {
  Err(missing("fixed_binding"))
}
