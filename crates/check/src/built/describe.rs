//! Writes the functions that explain a failed assert.

use crate::built::helpers::joined;
use crate::state::{Build, Checker, Kind};
use peak_bytecode::program::{Type, types};
use peak_ir::{Comparison, Op, Slot};
use peak_source::{Result, Span};

impl<'t> Checker<'t> {
  pub(crate) fn build_describe(&mut self, ty: Type, span: Span) -> Result<()> {
    if matches!(self.kind(ty), Some(Kind::Record)) {
      return self.describe_record(ty, span);
    }
    for i in 0..self.members(ty).len() {
      self.describe_variant(ty, i, span)?;
    }
    self.return_text("", span);
    Ok(())
  }

  /// A part is described, or shown if this is the `Display` of the whole.
  fn part_text(&mut self, ty: Type, span: Span) -> Result<()> {
    if !self.active().is_some_and(|function| function.build == Build::Show) {
      return self.describe_value(ty, span);
    }
    if !self.display_value(ty, span)? {
      self.format_number(ty, span);
    }
    Ok(())
  }

  fn describe_record(&mut self, ty: Type, span: Span) -> Result<()> {
    if self.is_type_map(ty) {
      self.return_text("TypeMap { .. }", span);
      return Ok(());
    }
    let tuple = self.is_tuple(ty);
    let name = self.definition(ty).name.clone();
    let name = name.as_deref().unwrap_or("");
    let count = self.members(ty).len();
    let mut separator = match () {
      () if tuple => "(".to_owned(),
      () if !name.is_empty() => joined(name, " { ", ""),
      () => "{ ".to_owned(),
    };
    for i in 0..count {
      if tuple {
        self.emit_text(&separator, span);
      } else {
        let field = self.members(ty)[i].name.clone();
        let line = joined(&separator, field.as_deref().unwrap_or(""), ": ");
        self.emit_text(&line, span);
      }
      self.read_field(0, ty, i as u32, span);
      let field = self.payload_type(ty, i);
      self.part_text(field, span)?;
      separator = ", ".to_owned();
    }
    let close = match () {
      () if tuple && count == 0 => "()".to_owned(),
      () if tuple => ")".to_owned(),
      () if count > 0 => " }".to_owned(),
      () if !name.is_empty() => joined(name, " {}", ""),
      () => "{}".to_owned(),
    };
    self.emit_text(&close, span);
    self.emit(Op::Concat(count as u32 * 2 + 1), types::TEXT, span);
    self.emit(Op::Return, types::EMPTY, span);
    Ok(())
  }

  fn describe_variant(&mut self, ty: Type, index: usize, span: Span) -> Result<()> {
    let variant = self.members(ty)[index].clone();
    let written = variant.name.as_deref().unwrap_or("");
    let name = match self.kind(ty) {
      Some(Kind::Enum) => joined(self.definition(ty).name.as_deref().unwrap_or(""), ".", written),
      _ => written.to_owned(),
    };
    let payload = variant.payload;
    self.test_variant(0, ty, index as u32, 1, span, |checker| {
      if payload == types::EMPTY {
        checker.return_text(&name, span);
      } else if payload == types::VOID {
        checker.return_text(&joined(&name, "()", ""), span);
      } else {
        // Several values are in a tuple, which shows the parentheses.
        let open = if variant.boxed { name } else { joined(&name, "(", "") };
        checker.emit_text(&open, span);
        checker.read_slot(payload, 1, span);
        checker.part_text(payload, span)?;
        checker.emit_text(if variant.boxed { "" } else { ")" }, span);
        checker.emit(Op::Concat(3), types::TEXT, span);
        checker.emit(Op::Return, types::EMPTY, span);
      }
      Ok(())
    })
  }

  /// Returns the difference between two values on the stack, if there is one.
  pub(crate) fn return_difference(&mut self, ty: Type, name: &str, slot: Slot, span: Span) -> Result<()> {
    self.differ_values(ty, span)?;
    let place = peak_ir::Place { slot, variable: None, shared: None };
    self.emit(Op::Set(place), types::TEXT, span);
    self.read_slot(types::TEXT, slot, span);
    self.emit_text("", span);
    let op = Op::Compare { operator: Comparison::Different, operand: types::TEXT };
    self.emit(op, types::BOOLEAN, span);
    let (body, ()) = self.nested(|checker| {
      checker.emit_text(&joined(".", name, ""), span);
      checker.read_slot(types::TEXT, slot, span);
      checker.emit(Op::Concat(2), types::TEXT, span);
      checker.emit(Op::Return, types::EMPTY, span);
      Ok(())
    })?;
    self.emit(Op::If { body, otherwise: Vec::new() }, types::EMPTY, span);
    Ok(())
  }

  pub(crate) fn build_differ(&mut self, ty: Type, span: Span) -> Result<()> {
    let record = matches!(self.kind(ty), Some(Kind::Record));
    for i in 0..self.members(ty).len() {
      let part = self.payload_type(ty, i);
      let tag = i as u32;
      if record {
        self.read_field(0, ty, tag, span);
        self.read_field(1, ty, tag, span);
        let name = self.field_name(ty, i);
        self.return_difference(part, &name, 2 + tag, span)?;
        continue;
      }
      if part == types::EMPTY || part == types::VOID {
        continue;
      }
      let name = self.members(ty)[i].name.clone();
      self.test_variant(0, ty, tag, 2, span, |checker| {
        checker.test_variant(1, ty, tag, 3, span, |checker| {
          checker.read_slot(part, 2, span);
          checker.read_slot(part, 3, span);
          checker.return_difference(part, name.as_deref().unwrap_or(""), 4, span)?;
          checker.return_text("", span);
          Ok(())
        })
      })?;
    }
    if record {
      self.return_text("", span);
      return Ok(());
    }
    self.read_slot(ty, 0, span);
    self.read_slot(ty, 1, span);
    self.call_prelude("differ_values", &[ty], span)?;
    self.emit(Op::Return, types::EMPTY, span);
    Ok(())
  }
}
