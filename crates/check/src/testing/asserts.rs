//! assert, assert.close and assert.fails.

use crate::base::{error, internal};
use crate::calls::arguments::{call_arguments, unexpected_argument};
use crate::state::{Checker, Compared, Kind};
use crate::testing::show::Detail;
use crate::variables::hidden;
use peak_bytecode::number::is_float;
use peak_bytecode::program::{SUCCESS_TAG, Type, types};
use peak_ir::{Arithmetic, Comparison, Expectation, Instruction, Op, Place};
use peak_source::{Result, Span};
use peak_syntax::ast::{BinaryOperator, Expr, ExprKind};

impl<'t> Checker<'t> {
  pub(crate) fn assert_condition(
    &mut self,
    condition: &'t Expr,
    message: Option<&'t Expr>,
    span: Span,
  ) -> Result<()> {
    if let ExprKind::Binary { operator: BinaryOperator::And, left, right } = &condition.kind {
      // Each side fails on its own, so the error points to the false one.
      self.assert_condition(left, message, left.start)?;
      return self.assert_condition(right, message, right.start);
    }
    let found = self.expected_expression(condition, types::EMPTY)?;
    if found != types::BOOLEAN {
      return Err(self.mismatch(condition.whole(), "C216", "The condition has to be", types::BOOLEAN, found));
    }
    if let ExprKind::Binary { operator, .. } = &condition.kind {
      if let Some(compared) = self.compared {
        return self.assert_compared(compared, *operator, message, span);
      }
      if let Some(&Instruction { op: Op::Compare { operator, operand }, .. }) = self.region.last() {
        return self.assert_sides(condition, operator, operand, message, span);
      }
    }
    let outer = self.begin_failure(message, span)?;
    let inner = match &condition.kind {
      ExprKind::Unary { value, .. } => value,
      _ => condition,
    };
    let mut detail = Detail::default();
    if self.path_text(inner).is_none() {
      self.show_variables(&mut detail, inner)?;
    }
    self.end_failure(&detail, outer, span);
    Ok(())
  }

  /// A function did the comparison. Keeps both values before its call.
  fn assert_compared(
    &mut self,
    compared: Compared,
    operator: BinaryOperator,
    message: Option<&'t Expr>,
    span: Span,
  ) -> Result<()> {
    let ty = compared.ty;
    if compared.values > self.region.len() {
      return Err(internal("a comparison that is not in this region"));
    }
    let call = self.region.split_off(compared.values);
    let right = self.store_hidden(ty, span);
    let left = self.store_hidden(ty, span);
    self.read_slot(ty, left, span);
    self.read_slot(ty, right, span);
    self.region.extend(call);
    let outer = self.begin_failure(message, span)?;
    self.read_slot(ty, left, span);
    self.read_slot(ty, right, span);
    let name = match operator {
      BinaryOperator::Equal => "show_difference",
      _ => "show_sides",
    };
    self.call_prelude(name, &[ty], span)?;
    self.emit(Op::Assert, types::EMPTY, span);
    let body = self.leave(outer);
    self.emit(Op::If { body, otherwise: Vec::new() }, types::EMPTY, span);
    Ok(())
  }

  /// Turns the last comparison into the store of its right side.
  fn assert_sides(
    &mut self,
    condition: &'t Expr,
    operator: Comparison,
    ty: Type,
    message: Option<&'t Expr>,
    span: Span,
  ) -> Result<()> {
    let right = self.add_local(hidden(ty));
    let last = self.region.last_mut().ok_or_else(|| internal("a lost comparison"))?;
    last.op = Op::Set(Place { slot: right, variable: None, shared: None });
    last.ty = ty;
    let left = self.store_hidden(ty, span);
    self.read_slot(ty, left, span);
    self.read_slot(ty, right, span);
    self.emit(Op::Compare { operator, operand: ty }, types::BOOLEAN, condition.mark);
    let outer = self.begin_failure(message, span)?;
    let mut detail = Detail::default();
    self.show_value(&mut detail, "  left:  ", ty, left, None, span)?;
    self.show_value(&mut detail, "  right: ", ty, right, None, span)?;
    self.show_calls(&mut detail, condition)?;
    self.end_failure(&detail, outer, span);
    Ok(())
  }

  /// Works in the type of the first number, and turns an int literal into a
  /// float.
  pub(crate) fn float_argument(&mut self, node: &'t Expr, expected: Type) -> Result<Type> {
    let mut ty = self.expected_expression(node, expected)?;
    if expected == types::EMPTY && !is_float(ty) {
      ty = self.adapt(ty, self.literal, types::F64)?;
    }
    if !is_float(ty) || (expected != types::EMPTY && ty != expected) {
      return Err(error(node.start, "C210", "assert.close expects floats of one type"));
    }
    Ok(ty)
  }

  /// Both differences must be small, which is never true with NaN.
  pub(crate) fn assert_close(&mut self, node: &'t Expr, span: Span) -> Result<()> {
    let [value, expected, margin] = call_arguments(node) else {
      return Err(error(node.close, "C100", "Write assert.close(value, expected, margin)"));
    };
    let ty = self.float_argument(value, types::EMPTY)?;
    let left = self.store_hidden(ty, span);
    self.float_argument(expected, ty)?;
    let right = self.store_hidden(ty, span);
    self.float_argument(margin, ty)?;
    let margin = self.store_hidden(ty, span);
    let within = |checker: &mut Self, first, second| {
      checker.read_slot(ty, first, span);
      checker.read_slot(ty, second, span);
      checker.emit(Op::Arithmetic(Arithmetic::Subtract), ty, span);
      checker.read_slot(ty, margin, span);
      let op = Op::Compare { operator: Comparison::LessEqual, operand: ty };
      checker.emit(op, types::BOOLEAN, span);
    };
    within(self, left, right);
    let (other, ()) = self.nested(|checker| {
      within(checker, right, left);
      Ok(())
    })?;
    self.emit(Op::And(other), types::BOOLEAN, span);
    let mut detail = Detail::default();
    let outer = self.begin_failure(None, span)?;
    self.show_value(&mut detail, "  value:    ", ty, left, None, span)?;
    self.show_value(&mut detail, "  expected: ", ty, right, None, span)?;
    self.show_value(&mut detail, "  margin:   ", ty, margin, None, span)?;
    self.end_failure(&detail, outer, span);
    Ok(())
  }

  pub(crate) fn expected_text(&mut self, call: &'t Expr, index: usize, span: Span) -> Result<()> {
    let arguments = call_arguments(call);
    if arguments.len() > index + 1 {
      return Err(error(unexpected_argument(call, index + 1), "C100", "Too many arguments"));
    }
    match arguments.get(index) {
      None => self.emit_text("", span),
      Some(argument) => {
        if self.expected_expression(argument, types::EMPTY)? != types::TEXT {
          return Err(error(argument.start, "C241", "Expected the text of the error"));
        }
      }
    }
    Ok(())
  }

  /// Unwraps the value where it can stop.
  pub(crate) fn assert_fails(&mut self, node: &'t Expr, span: Span) -> Result<()> {
    let Some(value) = call_arguments(node).first() else {
      return Err(error(node.close, "C104", "Missing argument"));
    };
    let ty = self.expected_expression(value, types::EMPTY)?;
    if !self.is_failure(ty) {
      return Err(error(value.start, "C282", "Expected an Option or Result"));
    }
    let slot = self.store_hidden(ty, span);
    self.expected_text(node, 1, span)?;
    let (body, ()) = self.nested(|checker| {
      checker.read_slot(ty, slot, span);
      if matches!(checker.kind(ty), Some(Kind::Option)) {
        let payload = checker.payload_type(ty, SUCCESS_TAG as usize);
        checker.emit(Op::UnwrapOption, payload, span);
      } else {
        checker.unwrap_result(ty, true, span)?;
      }
      checker.emit(Op::Drop, types::EMPTY, span);
      Ok(())
    })?;
    self.emit(Op::Stops { kind: Expectation::Error, body }, types::EMPTY, span);
    Ok(())
  }

  /// "assert" is a normal name if the program declares it.
  pub(crate) fn is_assert(&self, node: &Expr) -> bool {
    matches!(&node.kind, ExprKind::Name { name, ty: None } if &*name.text == "assert")
      && self.find_local("assert").is_none()
      && self.find_global("assert").is_none()
      && self.find_function(types::EMPTY, "assert").is_none()
      && self.find_import("assert").is_none()
  }

  /// `assert(condition)`, `assert(condition, message)`, `assert.close` and
  /// `assert.fails`. False if the expression is not an assert.
  pub(crate) fn assertion(&mut self, node: &'t Expr) -> Result<bool> {
    let ExprKind::Call { left, arguments } = &node.kind else {
      return Ok(false);
    };
    let span = node.start;
    if let ExprKind::Member { left: owner, name, .. } = &left.kind
      && self.is_assert(owner)
    {
      match &*name.text {
        "close" => self.assert_close(node, span)?,
        "fails" => self.assert_fails(node, span)?,
        word @ ("stops" | "prints") => {
          let message = format!("Write the code to check in braces after assert.{word}(...)");
          return Err(error(name.span, "C327", message));
        }
        word => {
          let message = format!("Unknown 'assert.{word}'. Use close, fails, stops or prints");
          return Err(error(name.span, "C327", message));
        }
      }
      return Ok(true);
    }
    if !self.is_assert(left) {
      return Ok(false);
    }
    let Some(condition) = arguments.first() else {
      return Err(error(node.close, "C104", "Missing argument"));
    };
    if arguments.len() > 2 {
      return Err(error(unexpected_argument(node, 2), "C100", "Too many arguments"));
    }
    self.assert_condition(condition, arguments.get(1), span)?;
    Ok(true)
  }
}
