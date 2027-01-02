//! Literal numbers that adapt to their context, tuples, lists and fills.

use crate::base::{error, internal};
use crate::expressions::binary::number_name;
use crate::state::{Checker, Kind, Literal};
use peak_bytecode::decimal::Decimal;
use peak_bytecode::number;
use peak_bytecode::program::{MAX_MEMBERS, Type, types};
use peak_ir::{Arithmetic, Op};
use peak_source::Result;
use peak_syntax::ast::{Expr, ExprKind};

impl<'t> Checker<'t> {
  /// Changes the type of a literal and of the operations inside it.
  pub(crate) fn adapt(&mut self, ty: Type, source: Literal, expected: Type) -> Result<Type> {
    if !source.constant || ty == expected || !number::is_number(expected) {
      return Ok(ty);
    }
    let float = number::is_float(expected);
    let decimal = expected == types::DECIMAL;
    if ty == types::DECIMAL || (number::is_float(ty) && !float && !decimal) {
      return Ok(ty);
    }
    let range = source.first..source.last;
    let region =
      self.region.get_mut(range).ok_or_else(|| internal("a literal outside of the current region"))?;
    if (float || decimal) && region.iter().any(|instruction| is_bit_operation(&instruction.op)) {
      return Ok(ty);
    }
    for instruction in region {
      instruction.ty = expected;
      let span = instruction.span;
      if decimal && let Some(text) = written(&instruction.op) {
        if let Op::Integer { large: Some(at), .. } = instruction.op {
          self.large_literals[at as usize].is_integer = false;
        }
        let value = Decimal::parse(text.as_bytes());
        let value = value.map_err(|_| error(span, "C003", "Number out of range for decimal"))?;
        instruction.op = Op::Decimal(value.to_string().into());
      }
      if let Op::Integer { number: value, large } = instruction.op {
        if let Some(at) = large {
          self.large_literals[at as usize].is_integer = !float && expected == types::INTEGER;
        }
        if float {
          let real = if large.is_some() { value.cast_unsigned() as f64 } else { value as f64 };
          instruction.op = Op::Real { value: real, text: "".into() };
        } else if !number::fits(value, large.is_some(), expected) {
          let name = number_name(expected)?;
          return Err(error(span, "C003", format!("Integer out of range for {name}")));
        }
      }
      if expected == types::F32
        && let Op::Real { value: real, .. } = &mut instruction.op
      {
        *real = f64::from(*real as f32);
        if *real > f64::from(f32::MAX) || *real < -f64::from(f32::MAX) {
          return Err(error(span, "C003", "Number out of range for f32"));
        }
      }
      if matches!(instruction.op, Op::Negate) && number::is_unsigned(expected) {
        return Err(error(span, "C204", "Operator '-' expects a signed number operand"));
      }
    }
    Ok(expected)
  }

  /// Gives a literal the type of the value beside it.
  pub(crate) fn unify(
    &mut self,
    left: &mut Type,
    first: Literal,
    right: &mut Type,
    second: Literal,
  ) -> Result<()> {
    if first.constant && !(second.constant && number::is_float(*left)) {
      *left = self.adapt(*left, first, *right)?;
    } else {
      *right = self.adapt(*right, second, *left)?;
    }
    Ok(())
  }

  pub(crate) fn tuple_literal(&mut self, node: &'t Expr, expected: Type) -> Result<Type> {
    let ExprKind::Tuple(values) = &node.kind else {
      return Err(internal("not a tuple"));
    };
    if values.len() > MAX_MEMBERS as usize {
      return Err(error(node.start, "C230", "Too many values"));
    }
    let known = self.is_tuple(expected) && self.members(expected).len() == values.len();
    let mut parts = Vec::with_capacity(values.len());
    let mut owned = Vec::with_capacity(values.len());
    for (index, value) in values.iter().enumerate() {
      let hint = if known { self.payload_type(expected, index) } else { types::EMPTY };
      let part = self.expected_expression(value, hint)?;
      self.require_value(part, value.start)?;
      parts.push(part);
      owned.push(self.gave_new_task());
    }
    self.owned_parts = owned;
    let ty = self.tuple_type(&parts);
    let order = (0..values.len() as u32).collect();
    self.emit(Op::Struct { order }, ty, node.start);
    Ok(ty)
  }

  /// Lists infer their element from the values. A literal number adapts to
  /// them.
  pub(crate) fn list_literal(&mut self, node: &'t Expr, expected: Type) -> Result<Type> {
    let ExprKind::List(values) = &node.kind else {
      return Err(internal("not a list"));
    };
    let known = self.is_list(expected);
    let mut element = if known { self.payload_type(expected, 0) } else { types::EMPTY };
    let count = values.len();
    if count == 0 && !known {
      let message = "Write the type of an empty list, as in let a: int[] = [];";
      return Err(error(node.start, "C299", message));
    }
    let mut sources = Vec::with_capacity(count);
    let mut parts = Vec::with_capacity(count);
    let mut constant = true;
    for value in values {
      let part = self.expected_expression(value, element)?;
      self.require_value(part, value.start)?;
      parts.push(part);
      sources.push(self.literal);
      if known {
        continue;
      }
      let floating = number::is_float(part) && !number::is_float(element);
      let adapts = constant && number::is_number(part) && (!self.literal.constant || floating);
      if element == types::EMPTY || adapts {
        element = part;
      }
      constant &= self.literal.constant;
    }
    for ((value, part), source) in values.iter().zip(parts).zip(sources) {
      if self.adapt(part, source, element)? != element {
        return Err(self.mismatch(value.whole(), "C305", "The elements of this list are", element, part));
      }
    }
    let length = if known { self.array_length(expected) } else { 0 };
    if length != 0 && length as usize != count {
      let message = format!("Expected {length} values but found {count}");
      return Err(error(node.close, "C300", message));
    }
    let ty = if known { expected } else { self.list_type(element, 0) };
    self.emit(Op::List { count: count as u32 }, ty, node.start);
    self.reject_changeable(ty, node.start)?;
    self.freeze(ty, node.start);
    self.origin = 0;
    Ok(ty)
  }

  /// Zero in a list.
  fn array_length(&self, ty: Type) -> u32 {
    match self.kind(ty) {
      Some(Kind::Array { length }) => length,
      _ => 0,
    }
  }

  /// Copies of the value would share anything that can change.
  pub(crate) fn is_mutable(&self, ty: Type, seen: &mut [bool]) -> bool {
    if ty < types::FIRST_ENUM {
      return false;
    }
    match seen.get_mut((ty - types::FIRST_ENUM) as usize) {
      Some(visited) if !*visited => *visited = true,
      _ => return false,
    }
    let fixed =
      self.is_enum(ty) || self.is_tuple(ty) || self.is_readonly_list(ty) || self.definition(ty).is_record;
    if !fixed {
      return true;
    }
    self.members(ty).iter().any(|member| self.is_mutable(member.payload, seen))
  }

  pub(crate) fn fill_literal(&mut self, node: &'t Expr, expected: Type) -> Result<Type> {
    let ExprKind::Fill { value, count } = &node.kind else {
      return Err(internal("not a fill"));
    };
    let known = self.is_list(expected);
    let element = if known { self.payload_type(expected, 0) } else { types::EMPTY };
    let actual = self.expected_expression(value, element)?;
    self.require_value(actual, value.start)?;
    if known && actual != element {
      return Err(self.mismatch(value.whole(), "C305", "The elements of this list are", element, actual));
    }
    let mut seen = vec![false; self.types.len()];
    if self.is_mutable(actual, &mut seen) {
      let message = "Every position would share the same value. Add them in a loop";
      return Err(error(value.start, "C306", message));
    }
    let length = if known { self.array_length(expected) } else { 0 };
    if length != 0 {
      let same =
        matches!(count.kind, ExprKind::Integer { number, negative: false } if number == u64::from(length));
      if !same {
        let message = format!("Expected the length {length} of the array");
        return Err(error(count.start, "C300", message));
      }
    }
    if self.expected_expression(count, types::INTEGER)? != types::INTEGER {
      return Err(error(count.whole(), "C303", "Expected an int length"));
    }
    let ty = if known { expected } else { self.list_type(actual, 0) };
    self.emit(Op::Fill, ty, node.start);
    self.origin = 0;
    Ok(ty)
  }

  /// The value is a record that nobody else has.
  pub(crate) fn fresh(&mut self, ty: Type) -> Type {
    self.origin = self.new_group(None);
    ty
  }
}

/// The text of a literal number.
fn written(op: &Op) -> Option<String> {
  match op {
    Op::Integer { number, large: Some(_) } => Some(number.cast_unsigned().to_string()),
    Op::Integer { number, large: None } => Some(number.to_string()),
    Op::Real { text, .. } => Some(text.to_string()),
    _ => None,
  }
}

fn is_bit_operation(op: &Op) -> bool {
  matches!(
    op,
    Op::Arithmetic(
      Arithmetic::BitAnd
        | Arithmetic::BitOr
        | Arithmetic::BitXor
        | Arithmetic::ShiftLeft
        | Arithmetic::ShiftRight
    ) | Op::BitNot
  )
}
