//! Small pieces of the functions that the compiler writes.

use crate::base::missing;
use crate::state::Checker;
use peak_bytecode::program::Type;
use peak_ir::Slot;
use peak_source::{Result, Span};

impl<'t> Checker<'t> {
  pub(crate) fn read_field(&mut self, slot: Slot, ty: Type, index: u32, span: Span) -> Result<()> {
    Err(missing("read_field"))
  }

  /// Runs the body if the value in the slot is that variant.
  pub(crate) fn test_variant(
    &mut self,
    slot: Slot,
    ty: Type,
    tag: u32,
    value: Slot,
    span: Span,
    body: impl FnOnce(&mut Self) -> Result<()>,
  ) -> Result<()> {
    Err(missing("test_variant"))
  }

  pub(crate) fn return_boolean(&mut self, value: bool, span: Span) {}

  pub(crate) fn return_text(&mut self, value: &str, span: Span) {}

  /// The name of a field, or the position in a tuple.
  pub(crate) fn field_name(&self, ty: Type, index: usize) -> String {
    String::new()
  }
}

pub(crate) fn joined(a: &str, b: &str, c: &str) -> String {
  [a, b, c].concat()
}
