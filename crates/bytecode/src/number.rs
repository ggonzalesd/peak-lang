//! Number types: their limits, operators and conversions.

mod text;

pub use text::{ParseError, format, parse};

use crate::program::{Type, types};
use crate::text::valid_character;

/// A value on the stack. An f32 is a double rounded after every operation. A
/// u64 keeps its bits in an i64, and a float too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Number(pub i64);

impl Number {
  pub fn from_real(value: f64) -> Self {
    Self(value.to_bits().cast_signed())
  }

  pub fn real(self) -> f64 {
    f64::from_bits(self.0.cast_unsigned())
  }
}

pub fn is_float(kind: Type) -> bool {
  kind == types::F32 || kind == types::F64
}

pub fn is_unsigned(kind: Type) -> bool {
  (types::U8..=types::U64).contains(&kind)
}

pub fn is_integer(kind: Type) -> bool {
  kind == types::INTEGER || (types::I8..=types::U64).contains(&kind)
}

pub fn is_number(kind: Type) -> bool {
  is_integer(kind) || is_float(kind) || kind == types::DECIMAL
}

/// These types print directly. Others need a conversion to text first.
pub fn is_printable(kind: Type) -> bool {
  kind != types::EMPTY && kind < types::CHAR && kind != types::U64 && !is_float(kind)
}

const NAMES: [(Type, &str); 13] = [
  (types::INTEGER, "int"),
  (types::I8, "i8"),
  (types::I16, "i16"),
  (types::I32, "i32"),
  (types::U8, "u8"),
  (types::U16, "u16"),
  (types::U32, "u32"),
  (types::U64, "u64"),
  (types::F32, "f32"),
  (types::F64, "float"),
  (types::DECIMAL, "decimal"),
  (types::CHAR, "char"),
  // Aliases go after the names that messages use.
  (types::INTEGER, "i64"),
];

/// The name of a number type or char.
pub fn name(kind: Type) -> Option<&'static str> {
  NAMES.iter().find(|entry| entry.0 == kind).map(|entry| entry.1)
}

/// The type with this name, or `types::EMPTY`.
pub fn from_name(name: &str) -> Type {
  if name == "f64" {
    return types::F64;
  }
  NAMES.iter().find(|entry| entry.1 == name).map_or(types::EMPTY, |entry| entry.0)
}

pub fn bits(kind: Type) -> u32 {
  match kind {
    types::I8 | types::U8 => 8,
    types::I16 | types::U16 => 16,
    types::I32 | types::U32 | types::F32 => 32,
    _ => 64,
  }
}

pub fn minimum(kind: Type) -> i64 {
  if is_unsigned(kind) { 0 } else { i64::MIN >> (64 - bits(kind)) }
}

/// The bits of the value for u64.
pub fn maximum(kind: Type) -> i64 {
  match kind {
    types::U64 => -1,
    _ => i64::MAX >> (64 - bits(kind) - u32::from(is_unsigned(kind))),
  }
}

/// Set `large` when an unsigned value exceeds the i64 range.
pub fn fits(value: i64, large: bool, kind: Type) -> bool {
  if kind == types::U64 {
    return large || value >= 0;
  }
  !large && value >= minimum(kind) && value <= maximum(kind)
}

/// True when every value of the first type exists in the second. One of them
/// is an integer.
pub fn widens(from: Type, to: Type) -> bool {
  if from == to {
    return true;
  }
  if from == types::DECIMAL || to == types::DECIMAL {
    return is_integer(from);
  }
  if from == types::CHAR || to == types::CHAR {
    return to != types::CHAR && bits(to) >= 32;
  }
  if is_unsigned(from) { bits(from) < bits(to) } else { !is_unsigned(to) && bits(from) <= bits(to) }
}

/// Keeps the low bits of the type and extends them again.
pub fn wrap(value: Number, kind: Type) -> Number {
  let unused = 64 - bits(kind);
  let high = value.0.cast_unsigned() << unused;
  Number(if is_unsigned(kind) { (high >> unused).cast_signed() } else { high.cast_signed() >> unused })
}

fn narrow(kind: Type, value: f64) -> f64 {
  if kind == types::F32 { f64::from(value as f32) } else { value }
}

fn operate_real(operator: u8, left: f64, right: f64) -> f64 {
  match operator {
    b'+' => left + right,
    b'-' => left - right,
    b'*' => left * right,
    b'/' => left / right,
    b'%' => left % right,
    _ => -left,
  }
}

const OVERFLOW: &str = "Integer overflow";

/// Operators use their bytecode instruction. Unary ones only read `left`.
pub fn operate(kind: Type, operator: u8, left: Number, right: Number) -> Result<Number, &'static str> {
  if is_float(kind) {
    return Ok(Number::from_real(narrow(kind, operate_real(operator, left.real(), right.real()))));
  }
  let (a, b) = (left.0, right.0);
  match operator {
    b'&' => return Ok(Number(a & b)),
    b'|' => return Ok(Number(a | b)),
    b'^' => return Ok(Number(a ^ b)),
    b'`' => return Ok(wrap(Number(!a), kind)),
    b'+' | b'-' | b'*' | b'/' | b'%' | b'_' => {}
    _ => return shift(kind, operator, a, b),
  }
  if matches!(operator, b'/' | b'%') && b == 0 {
    return Err("Division by zero");
  }
  if kind == types::U64 {
    let (a, b) = (a.cast_unsigned(), b.cast_unsigned());
    let value = match operator {
      b'+' => a.checked_add(b),
      b'-' => a.checked_sub(b),
      b'*' => a.checked_mul(b),
      b'/' => a.checked_div(b),
      b'%' => a.checked_rem(b),
      _ => 0u64.checked_sub(a),
    };
    return value.map(|value| Number(value.cast_signed())).ok_or(OVERFLOW);
  }
  let value = match operator {
    b'+' => a.checked_add(b),
    b'-' => a.checked_sub(b),
    b'*' => a.checked_mul(b),
    b'/' => a.checked_div(b),
    // The minimum by -1 has no quotient but its remainder is zero.
    b'%' => Some(a.checked_rem(b).unwrap_or(0)),
    _ => a.checked_neg(),
  };
  value.filter(|&value| fits(value, false, kind)).map(Number).ok_or(OVERFLOW)
}

fn shift(kind: Type, operator: u8, a: i64, b: i64) -> Result<Number, &'static str> {
  let amount = u32::try_from(b).ok().filter(|&amount| amount < bits(kind));
  let Some(amount) = amount else { return Err("Shift out of range") };
  if operator == b'{' {
    return Ok(wrap(Number((a.cast_unsigned() << amount).cast_signed()), kind));
  }
  Ok(Number(if kind == types::U64 { (a.cast_unsigned() >> amount).cast_signed() } else { a >> amount }))
}

/// Compares with one of the operators `= ~ < [ > ]`.
pub fn compare(kind: Type, operator: u8, left: Number, right: Number) -> bool {
  let (less, equal) = if is_float(kind) {
    let (left, right) = (left.real(), right.real());
    // Every comparison with NaN is false except inequality.
    if left.is_nan() || right.is_nan() {
      return operator == b'~';
    }
    (left < right, left == right)
  } else if kind == types::U64 {
    (left.0.cast_unsigned() < right.0.cast_unsigned(), left == right)
  } else {
    (left.0 < right.0, left == right)
  };
  match operator {
    b'=' => equal,
    b'~' => !equal,
    b'<' => less,
    b'[' => less || equal,
    b'>' => !less && !equal,
    _ => !less,
  }
}

/// Returns `None` if the value does not fit in the new type.
pub fn convert(value: Number, from: Type, to: Type) -> Option<Number> {
  if is_float(to) {
    let real = if is_float(from) {
      value.real()
    } else if to == types::F32 {
      // Rounds once, from the integer.
      f64::from(if from == types::U64 { value.0.cast_unsigned() as f32 } else { value.0 as f32 })
    } else if from == types::U64 {
      value.0.cast_unsigned() as f64
    } else {
      value.0 as f64
    };
    return Some(Number::from_real(narrow(to, real)));
  }
  if !is_float(from) {
    let valid = if to == types::CHAR {
      valid_character(value.0)
    } else {
      fits(value.0, from == types::U64 && value.0 < 0, to)
    };
    return valid.then_some(value);
  }
  // Both limits are powers of two, so they are exact.
  let whole = value.real().trunc();
  let limit = 2f64.powi((bits(to) - u32::from(!is_unsigned(to))).cast_signed());
  let lowest = if is_unsigned(to) { 0.0 } else { -limit };
  if !(whole < limit && whole >= lowest) {
    return None;
  }
  Some(Number(if to == types::U64 { (whole as u64).cast_signed() } else { whole as i64 }))
}

#[cfg(test)]
mod tests;
