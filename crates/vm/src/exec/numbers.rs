//! Operators, conversions, comparisons, hashes and natives.

use peak_bytecode::decimal::Decimal;
use peak_bytecode::number::{self, Number, ParseError};
use peak_bytecode::program::{FAILURE_TAG, Type, types};
use peak_bytecode::text::encode_character;

use crate::machine::{Machine, Run, fail, internal};
use crate::value::{Kind, Value};

/// Arguments of a native function.
const MAX_NATIVE_PARAMETERS: usize = 4;
/// Bytes of the text that a failed conversion quotes.
const QUOTED: usize = 40;

impl Machine<'_> {
  #[inline]
  pub(crate) fn integers(&mut self, operate: fn(i64, i64) -> Option<i64>) -> Run {
    let right = self.pop()?.bits;
    let left = self.pop()?.bits;
    let result = operate(left, right).ok_or_else(|| fail("Integer overflow"))?;
    self.push(Value::number(result));
    Ok(())
  }

  #[inline]
  pub(crate) fn with_integer(&mut self, operate: fn(i64, i64) -> Option<i64>, right: i64) -> Run {
    let left = self.task.stack.last_mut().ok_or_else(|| internal("empty stack"))?;
    let result = operate(left.bits, right).ok_or_else(|| fail("Integer overflow"))?;
    *left = Value::number(result);
    Ok(())
  }

  pub(crate) fn operate(&mut self, kind: Type, operator: u8) -> Run {
    if kind == types::DECIMAL {
      return self.operate_decimals(operator);
    }
    let right = Number(self.pop()?.bits);
    let left = if matches!(operator, b'_' | b'`') { right } else { Number(self.pop()?.bits) };
    if b"=~<>[]".contains(&operator) {
      self.push(Value::boolean(number::compare(kind, operator, left, right)));
      return Ok(());
    }
    let result = number::operate(kind, operator, left, right).map_err(fail)?;
    self.push(Value::number(result.0));
    Ok(())
  }

  /// Compares ints, chars, bools and texts.
  #[inline]
  pub(crate) fn compare(&mut self, mask: u8) -> Run {
    let holds = self.comparison(mask)?;
    self.push(Value::boolean(holds));
    Ok(())
  }

  #[inline]
  pub(crate) fn comparison(&mut self, mask: u8) -> Run<bool> {
    let right = self.pop()?;
    let left = self.pop()?;
    let order = if left.kind == Kind::Text {
      self.text(&left)?.cmp(self.text(&right)?)
    } else {
      left.bits.cmp(&right.bits)
    };
    // The order is -1, 0 or 1.
    Ok(mask >> (order as i8 + 1) & 1 != 0)
  }

  /// Mixes a value into a hash. Equal values give the same result, which is
  /// never negative.
  pub(crate) fn hash(&mut self, kind: Type) -> Run {
    let value = self.pop()?;
    let mut hash = self.pop()?.bits.cast_unsigned();
    if matches!(kind, types::TEXT | types::DECIMAL) {
      for &byte in self.text(&value)? {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
      }
    } else {
      // -0.0 is equal to 0.0, but has other bits.
      let zero = number::is_float(kind) && value.bits.cast_unsigned() << 1 == 0;
      hash ^= if zero { 0 } else { value.bits.cast_unsigned() };
    }
    hash = (hash ^ hash >> 32).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    hash = (hash ^ hash >> 29).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    self.push(Value::number(((hash ^ hash >> 32) & i64::MAX.cast_unsigned()).cast_signed()));
    Ok(())
  }

  pub(crate) fn new_error(&mut self, variant: u8, message: Vec<u8>) -> Run<Value> {
    let mut error = self.new_text(message)?;
    error.tags = u64::from(FAILURE_TAG) | u64::from(variant) << 8;
    Ok(error)
  }

  pub(crate) fn convert(&mut self, from: Type, to: Type) -> Run {
    if from == types::DECIMAL || to == types::DECIMAL {
      return self.convert_decimal(from, to);
    }
    let value = Number(self.pop()?.bits);
    if let Some(result) = number::convert(value, from, to) {
      self.push(Value::number(result.0));
      return Ok(());
    }
    self.does_not_fit(&number::format(value, from), to)
  }

  pub(super) fn does_not_fit(&mut self, value: &str, to: Type) -> Run {
    let name = number::name(to).ok_or_else(|| internal("unknown number type"))?;
    let error = self.new_error(0, std::format!("{value} does not fit in {name}").into_bytes())?;
    self.push(error);
    Ok(())
  }

  pub(crate) fn wrap(&mut self, to: Type) -> Run {
    let value = Number(self.pop()?.bits);
    self.push(Value::number(number::wrap(value, to).0));
    Ok(())
  }

  pub(crate) fn parse(&mut self, kind: Type) -> Run {
    let value = self.pop()?;
    let text = self.text(&value)?;
    let status = if kind == types::DECIMAL {
      match Decimal::parse(text) {
        Ok(result) => return self.push_decimal(result),
        Err(status) => status,
      }
    } else {
      match number::parse(text, kind) {
        Ok(result) => {
          self.push(Value::number(result.0));
          return Ok(());
        }
        Err(status) => status,
      }
    };
    // Quote a short prefix without splitting a UTF-8 character.
    let mut length = text.len().min(QUOTED);
    while length > 0 && text.get(length).is_some_and(|byte| byte & 0xC0 == 0x80) {
      length -= 1;
    }
    let name = number::name(kind).ok_or_else(|| internal("unknown number type"))?;
    let range = status == ParseError::Range;
    let problem = if range { "does not fit in" } else { "is not a valid" };
    let more: &[u8] = if length < text.len() { b"..." } else { b"" };
    let quoted = text.get(..length).unwrap_or_default();
    let end = std::format!("' {problem} {name}");
    let message = [b"'", quoted, more, end.as_bytes()].concat();
    let error = self.new_error(u8::from(range), message)?;
    self.push(error);
    Ok(())
  }

  /// The text of a number or of a char.
  pub(crate) fn format(&mut self, kind: Type) -> Run {
    if kind == types::DECIMAL {
      // The value already is its text.
      return Ok(());
    }
    let bits = self.pop()?.bits;
    let mut text = Vec::new();
    if kind == types::CHAR {
      encode_character(bits as u32, &mut text);
    } else {
      text = number::format(Number(bits), kind).into_bytes();
    }
    let value = self.new_text(text)?;
    self.push(value);
    Ok(())
  }

  pub(crate) fn native(&mut self, index: usize) -> Run {
    let native = *self.code.natives.get(index).ok_or_else(|| internal("unknown native"))?;
    let from = self.top_start(native.parameters.len())?;
    let mut arguments = [Number::default(); MAX_NATIVE_PARAMETERS];
    let arguments = arguments.get_mut(..native.parameters.len());
    let arguments = arguments.ok_or_else(|| internal("too many arguments"))?;
    for (argument, value) in arguments.iter_mut().zip(self.task.stack.iter().skip(from)) {
      *argument = Number(value.bits);
    }
    self.task.stack.truncate(from);
    let result = (native.call)(arguments);
    self.push(Value::number(result.0));
    Ok(())
  }
}
