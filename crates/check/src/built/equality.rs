//! Writes the functions that compare and hash the parts of a type.

use crate::state::{Checker, Kind};
use peak_bytecode::program::{Type, types};
use peak_ir::Op;
use peak_source::{Result, Span};

impl<'t> Checker<'t> {
  pub(crate) fn build_equal(&mut self, ty: Type, span: Span) -> Result<()> {
    let record = self.is_struct(ty);
    for i in 0..self.members(ty).len() {
      let part = self.payload_type(ty, i);
      let tag = i as u32;
      if record {
        self.read_field(0, ty, tag, span);
        self.read_field(1, ty, tag, span);
        self.equal_values(part, span)?;
        self.emit(Op::Not, types::BOOLEAN, span);
        let (body, ()) = self.nested(|checker| {
          checker.return_boolean(false, span);
          Ok(())
        })?;
        self.emit(Op::If { body, otherwise: Vec::new() }, types::EMPTY, span);
        continue;
      }
      self.test_variant(0, ty, tag, 2, span, |checker| {
        checker.test_variant(1, ty, tag, 3, span, |checker| {
          if part != types::EMPTY && part != types::VOID {
            checker.read_slot(part, 2, span);
            checker.read_slot(part, 3, span);
            checker.equal_values(part, span)?;
            checker.emit(Op::Return, types::EMPTY, span);
          } else {
            checker.return_boolean(true, span);
          }
          Ok(())
        })?;
        checker.return_boolean(false, span);
        Ok(())
      })?;
    }
    self.return_boolean(record, span);
    Ok(())
  }

  pub(crate) fn build_hash(&mut self, ty: Type, span: Span) -> Result<()> {
    let record = matches!(self.kind(ty), Some(Kind::Record));
    if record {
      self.emit(Op::Integer { number: 0, large: None }, types::INTEGER, span);
    }
    for i in 0..self.members(ty).len() {
      let part = self.payload_type(ty, i);
      let tag = i as u32;
      if record {
        self.read_field(0, ty, tag, span);
        self.hash_value(part, span)?;
        continue;
      }
      self.test_variant(0, ty, tag, 1, span, |checker| {
        let number = i64::from(tag) + 1;
        checker.emit(Op::Integer { number, large: None }, types::INTEGER, span);
        if part != types::EMPTY && part != types::VOID {
          checker.read_slot(part, 1, span);
          checker.hash_value(part, span)?;
        }
        checker.emit(Op::Return, types::EMPTY, span);
        Ok(())
      })?;
    }
    if !record {
      self.emit(Op::Integer { number: 0, large: None }, types::INTEGER, span);
    }
    self.emit(Op::Return, types::EMPTY, span);
    Ok(())
  }
}
