//! Instructions on basic values: constants, operators, conversions, text,
//! streams, natives and tests.

use super::TypeKind;
use super::region::{Check, Region, Verifier};
use crate::decimal::Decimal;
use crate::number::{self, Number};
use crate::program::{TestEvent, Type, types};
use crate::text::{TEXT_METHODS, Wrapper, valid_character};

impl Verifier<'_> {
  pub(super) fn constant(&mut self, region: &mut Region, op: u8) -> Check {
    let kind = match op {
      b'N' => {
        self.number(&mut region.pc, region.end, 64).ok_or("Truncated integer")?;
        types::INTEGER
      }
      b'i' => self.integer(region)?,
      b'R' => self.real(region)?,
      b'S' => {
        let rest = self.code.get(region.pc..region.end).unwrap_or_default();
        let length = rest.iter().position(|&byte| byte == 0).ok_or("Unterminated string")?;
        region.pc += length + 1;
        types::TEXT
      }
      b'n' => types::VOID,
      _ => types::BOOLEAN,
    };
    self.push(kind);
    Ok(())
  }

  /// An integer constant of another type than int.
  fn integer(&self, region: &mut Region) -> Check<Type> {
    let kind = self.operand(region, "Missing number type")?;
    let raw = self.number(&mut region.pc, region.end, 64).ok_or("Truncated integer")?;
    let value = zigzag(raw);
    let valid = if kind == types::CHAR {
      valid_character(value)
    } else {
      number::is_integer(kind) && number::fits(value, kind == types::U64 && value < 0, kind)
    };
    if valid { Ok(kind) } else { Err("Integer out of range") }
  }

  fn real(&self, region: &mut Region) -> Check<Type> {
    let kind = self.operand(region, "Missing number type")?;
    if !number::is_float(kind) && kind != types::DECIMAL {
      return Err("Expected a float type");
    }
    let rest = self.code.get(region.pc..region.end).unwrap_or_default();
    if kind == types::DECIMAL {
      let length = rest.iter().position(|&byte| byte == 0).ok_or("Unterminated decimal")?;
      let text = rest.get(..length).unwrap_or_default();
      let value = Decimal::parse(text).map_err(|_| "Invalid decimal value")?;
      region.pc += length + 1;
      // Equal values are compared as texts.
      return if value.to_string().as_bytes() == text { Ok(kind) } else { Err("Invalid decimal value") };
    }
    let bytes = rest.first_chunk::<8>().ok_or("Truncated float")?;
    region.pc += 8;
    let value = Number(i64::from_le_bytes(*bytes)).real();
    if kind == types::F32 && !value.is_nan() && f64::from(value as f32) != value {
      return Err("Invalid f32 value");
    }
    Ok(kind)
  }

  /// The operands on top of the stack become the result of an operator.
  pub(super) fn operator(&mut self, region: &Region, kind: Type, op: u8) -> Check {
    if !b"+-*/%_&|^`{}=~<>[]".contains(&op) {
      return Err("Unknown operator");
    }
    if !number::is_integer(kind) && b"&|^`{}".contains(&op) {
      return Err("Invalid float operator");
    }
    if number::is_unsigned(kind) && op == b'_' {
      return Err("Invalid unary operand");
    }
    let count = if matches!(op, b'_' | b'`') { 1 } else { 2 };
    if self.depth(region) < count {
      return Err("Stack underflow");
    }
    for _ in 0..count {
      self.expect(region, kind, "Invalid number operands")?;
    }
    self.push(if b"=~<>[]".contains(&op) { types::BOOLEAN } else { kind });
    Ok(())
  }

  /// An operator on a number type other than int.
  pub(super) fn typed_operator(&mut self, region: &mut Region) -> Check {
    let kind = self.operand(region, "Missing number type")?;
    if !number::is_number(kind) {
      return Err("Expected a number type");
    }
    if region.pc == region.end {
      return Err("Missing operator");
    }
    let op = *self.code.get(region.pc).ok_or("Missing operator")?;
    region.pc += 1;
    self.operator(region, kind, op)
  }

  pub(super) fn comparison(&mut self, region: &Region, op: u8) -> Check {
    let &[left, right] = self.last(region, 2, "Stack underflow")? else {
      return Err("Stack underflow");
    };
    if left != right
      || (right > types::BOOLEAN && right != types::CHAR)
      || (!matches!(op, b'=' | b'~') && right == types::BOOLEAN)
    {
      return Err("Invalid comparison");
    }
    self.truncate(2);
    self.push(types::BOOLEAN);
    Ok(())
  }

  /// True for a Result of a value with the enum of errors at `error`, which
  /// has `count` variants with a message.
  fn fallible(&self, result: Type, error: Type, count: usize) -> Option<Type> {
    let info = self.info(result)?;
    let &[success, failure] = info.members.as_slice() else { return None };
    let valid = info.kind == TypeKind::Result && failure == error && self.text_enum(error, count);
    valid.then_some(success)
  }

  /// An enum whose variants all have a message.
  pub(super) fn text_enum(&self, kind: Type, count: usize) -> bool {
    self.info(kind).is_some_and(|info| {
      info.kind == TypeKind::Enum
        && info.members.len() == count
        && info.members.iter().all(|&member| member == types::TEXT)
    })
  }

  pub(super) fn conversion(&mut self, region: &mut Region, op: u8) -> Check {
    let from = self.operand(region, "Missing number type")?;
    let result = self.operand(region, "Missing conversion type")?;
    let invalid = "Invalid conversion operand";
    if self.depth(region) == 0 || (!number::is_number(from) && from != types::CHAR) {
      return Err(invalid);
    }
    self.expect(region, from, invalid)?;
    let to = if op == b'Y' {
      let success = self.fallible(result, types::CAST_ERROR, 1);
      success.ok_or("Invalid conversion signature")?
    } else {
      result
    };
    if from == types::CHAR || to == types::CHAR {
      // Integers can only become a char after a check.
      let other = if from == types::CHAR { to } else { from };
      if from == to || op == b'y' || (op == b'v' && to == types::CHAR) || !number::is_integer(other) {
        return Err("Invalid conversion");
      }
    } else if !number::is_number(to) || (op == b'y' && !(number::is_integer(from) && number::is_integer(to)))
    {
      return Err("Invalid conversion");
    }
    if op == b'v' && !number::is_float(to) && (number::is_float(from) || !number::widens(from, to)) {
      return Err("Unsafe conversion");
    }
    self.push(result);
    Ok(())
  }

  pub(super) fn parse(&mut self, region: &mut Region) -> Check {
    let result = self.operand(region, "Missing conversion type")?;
    let success = self.fallible(result, types::PARSE_ERROR, 2);
    if !success.is_some_and(number::is_number) {
      return Err("Invalid conversion signature");
    }
    self.expect(region, types::TEXT, "Expected text operand")?;
    self.push(result);
    Ok(())
  }

  pub(super) fn value_instruction(&mut self, region: &mut Region, op: u8) -> Check {
    match op {
      b'e' => {
        let kind = self.operand(region, "Missing number type")?;
        let message = "Expected number operand";
        if self.depth(region) == 0 || (!number::is_number(kind) && kind != types::CHAR) {
          return Err(message);
        }
        self.expect(region, kind, message)?;
        self.push(types::TEXT);
      }
      b'$' => {
        let count = self.operand(region, "Missing part count")? as usize;
        if count == 0 || self.depth(region) < count {
          return Err("Stack underflow");
        }
        for _ in 0..count {
          self.printable(region)?;
        }
        self.push(types::TEXT);
      }
      b'q' => {
        let kind = self.operand(region, "Missing hash type")?;
        let message = "Invalid hash operands";
        if kind == types::EMPTY || kind > types::DECIMAL {
          return Err(message);
        }
        if self.last(region, 2, message)? != [types::INTEGER, kind] {
          return Err(message);
        }
        self.truncate(1);
      }
      _ => {
        if self.depth(region) == 0 || self.top() != Some(types::BOOLEAN) {
          return Err("Invalid unary operand");
        }
      }
    }
    Ok(())
  }

  fn printable(&mut self, region: &Region) -> Check {
    let message = "Expected printable value";
    if !number::is_printable(self.pop(region, message)?) {
      return Err(message);
    }
    Ok(())
  }

  pub(super) fn stream(&mut self, region: &Region, op: u8) -> Check {
    let io_error = self.text_enum(types::IO_ERROR, 6);
    if op == b'r' {
      let line = self.info(types::LINE_OPTION);
      let line =
        line.is_some_and(|info| info.kind == TypeKind::Option && info.members[..] == [types::TEXT, 0]);
      let result = self.info(types::LINE_RESULT).is_some_and(|info| {
        info.kind == TypeKind::Result && info.members[..] == [types::LINE_OPTION, types::IO_ERROR]
      });
      if !result || !line || !io_error {
        return Err("Invalid input signature");
      }
      self.push(types::LINE_RESULT);
      return Ok(());
    }
    let result = self.info(types::WRITE_RESULT).is_some_and(|info| {
      info.kind == TypeKind::Result && info.members[..] == [types::VOID, types::IO_ERROR]
    });
    if !result || !io_error {
      return Err("Invalid output signature");
    }
    if self.depth(region) == 0 {
      return Err("Stack underflow");
    }
    self.printable(region)?;
    self.push(types::WRITE_RESULT);
    Ok(())
  }

  pub(super) fn test_instruction(&mut self, region: &mut Region, op: u8) -> Check {
    match op {
      b'3' => {
        let first = self.operand(region, "Missing test range")?;
        let last = self.operand(region, "Missing test range")?;
        if first >= last {
          return Err("Invalid test range");
        }
        self.push(types::BOOLEAN);
      }
      b'4' => {
        let event = self.operand(region, "Missing test event")?;
        if event < TestEvent::Started as u32 || event > TestEvent::NoCase as u32 {
          return Err("Invalid test event");
        }
      }
      b'5' => {
        let message = "Expected string operands";
        if self.last(region, 2, message)? != [types::TEXT, types::TEXT] {
          return Err(message);
        }
        self.truncate(2);
      }
      b'6' => self.push(types::BOOLEAN),
      _ => self.expect(region, types::TEXT, "Expected string operand")?,
    }
    Ok(())
  }

  pub(super) fn text_method(&mut self, region: &mut Region) -> Check {
    let id = self.operand(region, "Missing text method")?;
    let result = self.operand(region, "Missing text method")?;
    let method = TEXT_METHODS.get(id as usize).ok_or("Unknown text method")?;
    let wrapped = match method.wrapper {
      Wrapper::Plain => result == method.result,
      wrapper => {
        let expected = if wrapper == Wrapper::Optional { TypeKind::Option } else { TypeKind::List };
        self.kind(result) == Some(expected) && self.member(result, 0) == Some(method.result)
      }
    };
    if !wrapped {
      return Err("Invalid text method signature");
    }
    let count = method.parameters.len() + 1;
    if self.depth(region) < count {
      return Err("Stack underflow");
    }
    if method.wrapper == Wrapper::Listed {
      // The VM keeps the list and its next element on the stack.
      self.push(result);
      self.push(method.result);
      self.truncate(2);
    }
    let operands = self.last(region, count, "Stack underflow")?;
    let Some((&text, arguments)) = operands.split_first() else { return Err("Stack underflow") };
    if text != types::TEXT {
      return Err("Expected text operand");
    }
    if arguments != method.parameters {
      return Err("Invalid argument type");
    }
    self.truncate(count);
    self.push(result);
    Ok(())
  }

  pub(super) fn native(&mut self, region: &mut Region) -> Check {
    let missing = "Missing native function";
    let index = self.operand(region, missing)? as usize;
    let size = self.operand(region, missing)? as usize;
    let end = region.pc.checked_add(size).filter(|&end| end <= region.end).ok_or(missing)?;
    let name = self.code.get(region.pc..end).ok_or(missing)?;
    // The function is found the first time that its index appears.
    let native = std::str::from_utf8(name).ok().and_then(self.find_native);
    let native = native.ok_or("Unknown native function, this file needs another version of Peak")?;
    if index > self.natives.len() {
      return Err("Invalid native index");
    }
    if index == self.natives.len() {
      self.natives.push(native);
    }
    if !self.natives.get(index).is_some_and(|&known| std::ptr::eq(known, native)) {
      return Err("Invalid native index");
    }
    let count = native.parameters.len();
    if self.last(region, count, "Stack underflow")? != native.parameters {
      return Err("Invalid argument type");
    }
    self.truncate(count);
    self.push(native.result);
    region.pc = end;
    Ok(())
  }
}

/// Zigzag places the sign in the lowest bit.
fn zigzag(raw: u64) -> i64 {
  (raw >> 1).cast_signed() ^ -(raw & 1).cast_signed()
}
