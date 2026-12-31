//! Small pieces of the functions that the compiler writes.

use crate::state::Checker;
use peak_bytecode::program::{Type, types};
use peak_ir::{Op, Slot};
use peak_source::{Result, Span};

impl<'t> Checker<'t> {
  pub(crate) fn read_field(&mut self, slot: Slot, ty: Type, index: u32, span: Span) {
    self.read_slot(ty, slot, span);
    let field = self.payload_type(ty, index as usize);
    self.emit(Op::Field(index), field, span);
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
    self.read_slot(ty, slot, span);
    let payload = self.payload_type(ty, tag as usize);
    let (body, ()) = self.nested(body)?;
    let op = Op::IfVariant { tag, slot: value, body, otherwise: Vec::new() };
    self.emit(op, payload, span);
    Ok(())
  }

  pub(crate) fn return_boolean(&mut self, value: bool, span: Span) {
    self.emit(Op::Boolean(value), types::BOOLEAN, span);
    self.emit(Op::Return, types::EMPTY, span);
  }

  pub(crate) fn return_text(&mut self, value: &str, span: Span) {
    self.emit_text(value, span);
    self.emit(Op::Return, types::EMPTY, span);
  }

  /// The name of a field, or the position in a tuple.
  pub(crate) fn field_name(&self, ty: Type, index: usize) -> String {
    if self.is_tuple(ty) {
      return index.to_string();
    }
    let name = self.members(ty).get(index).and_then(|member| member.name.as_deref());
    name.unwrap_or("").to_owned()
  }
}

pub(crate) fn joined(a: &str, b: &str, c: &str) -> String {
  [a, b, c].concat()
}
