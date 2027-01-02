//! Exact decimal numbers, with 38 digits at most.
//!
//! A result with more digits is rounded to the last one that fits. Its text is
//! always the shortest one, so two equal values have the same text.

mod wide;

use std::cmp::Ordering;
use std::fmt::{Display, Formatter};

use crate::number::ParseError;
use wide::Wide;

/// Digits of a value, and digits after its point.
pub const DIGITS: u32 = 38;
const OVERFLOW: &str = "Decimal overflow";
const LIMIT: u128 = 10u128.pow(DIGITS);

/// `digits` divided by ten `scale` times. Without useless zeros at the end, so
/// a value is only written in one way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Decimal {
  negative: bool,
  digits: u128,
  scale: u32,
}

impl Decimal {
  /// The sign does not matter in a zero.
  fn new(negative: bool, mut digits: u128, mut scale: u32) -> Self {
    while scale > 0 && digits.is_multiple_of(10) {
      digits /= 10;
      scale -= 1;
    }
    Self { negative: negative && digits != 0, digits, scale }
  }

  pub fn integer(value: i128) -> Self {
    Self::new(value < 0, value.unsigned_abs(), 0)
  }

  /// None if its integer part has too many digits.
  fn rounded(negative: bool, digits: Wide, scale: u32) -> Option<Self> {
    let extra = digits.digits().saturating_sub(DIGITS).max(scale.saturating_sub(DIGITS));
    if extra == 0 {
      return Some(Self::new(negative, digits.narrow()?, scale));
    }
    let scale = scale.checked_sub(extra)?;
    let (kept, last) = digits.without(extra - 1).split(10);
    let kept = kept.narrow()? + u128::from(last >= 5);
    if kept < LIMIT {
      return Some(Self::new(negative, kept, scale));
    }
    Some(Self::new(negative, kept / 10, scale.checked_sub(1)?))
  }

  pub fn negated(self) -> Self {
    Self { negative: !self.negative && self.digits != 0, ..self }
  }

  /// Both digits with the same scale.
  fn aligned(self, other: Self) -> (Wide, Wide, u32) {
    let scale = self.scale.max(other.scale);
    let wide = |value: Self| Wide::new(value.digits).shifted(scale - value.scale);
    (wide(self), wide(other), scale)
  }

  fn plus(self, other: Self) -> Option<Self> {
    let (left, right, scale) = self.aligned(other);
    if self.negative == other.negative {
      return Self::rounded(self.negative, left.plus(right), scale);
    }
    match left.cmp(&right) {
      Ordering::Less => Self::rounded(other.negative, right.minus(left), scale),
      _ => Self::rounded(self.negative, left.minus(right), scale),
    }
  }

  fn times(self, other: Self) -> Option<Self> {
    let digits = Wide::product(self.digits, other.digits);
    Self::rounded(self.negative != other.negative, digits, self.scale + other.scale)
  }

  fn divided(self, other: Self) -> Option<Self> {
    let length = |value: Self| Wide::new(value.digits).digits();
    // The quotient gets a digit more than a value holds, to round it.
    let mut added = DIGITS + 1 + length(other) - length(self).min(DIGITS);
    if self.digits.is_multiple_of(other.digits) {
      added = other.scale.saturating_sub(self.scale);
    }
    let (quotient, _) = Wide::new(self.digits).shifted(added).divided(other.digits);
    if quotient.is_zero() {
      return Some(Self::default());
    }
    let scale = (self.scale + added).checked_sub(other.scale)?;
    Self::rounded(self.negative != other.negative, quotient, scale)
  }

  /// With the sign of the left side, as in an int.
  fn rest(self, other: Self) -> Option<Self> {
    let (left, right, scale) = self.aligned(other);
    let rest = match right.narrow().filter(|&divisor| divisor < LIMIT) {
      Some(divisor) => left.divided(divisor).1,
      // Such a divisor is larger than the left side, which did not change.
      None => self.digits,
    };
    Some(Self::new(self.negative, rest, scale))
  }

  /// Operators use their bytecode instruction.
  pub fn operate(self, operator: u8, other: Self) -> Result<Self, &'static str> {
    if matches!(operator, b'/' | b'%') && other.digits == 0 {
      return Err("Division by zero");
    }
    let result = match operator {
      b'+' => self.plus(other),
      b'-' => self.plus(other.negated()),
      b'*' => self.times(other),
      b'/' => self.divided(other),
      b'%' => self.rest(other),
      _ => return Err("Unknown operator"),
    };
    result.ok_or(OVERFLOW)
  }

  /// Without its decimals. None if it does not fit.
  pub fn whole(self) -> Option<i128> {
    let whole = i128::try_from(self.digits / 10u128.checked_pow(self.scale)?).ok()?;
    Some(if self.negative { -whole } else { whole })
  }

  /// A text has digits, a sign, a point and an exponent, as the one of a float.
  /// It is never rounded: a value that does not fit is an error.
  pub fn parse(text: &[u8]) -> Result<Self, ParseError> {
    let (negative, text) = match text.strip_prefix(b"-") {
      Some(rest) => (true, rest),
      None => (false, text),
    };
    let end = text.iter().position(|byte| matches!(byte, b'e' | b'E')).unwrap_or(text.len());
    let (number, exponent) = text.split_at_checked(end).ok_or(ParseError::Invalid)?;
    let point = number.iter().position(|&byte| byte == b'.');
    let (whole, decimals) = number.split_at_checked(point.unwrap_or(number.len())).unwrap_or_default();
    let decimals = decimals.strip_prefix(b".").unwrap_or_default();
    let numeric = |part: &[u8]| !part.is_empty() && part.iter().all(u8::is_ascii_digit);
    if !numeric(whole) || (point.is_some() && !numeric(decimals)) {
      return Err(ParseError::Invalid);
    }
    let exponent = exponent_of(exponent)?;
    // Zeros at either side do not take the place of a digit.
    let mut all: &[u8] = &[whole, decimals].concat();
    while let Some(rest) = all.strip_prefix(b"0") {
      all = rest;
    }
    let length = all.len();
    while let Some(rest) = all.strip_suffix(b"0") {
      all = rest;
    }
    if all.is_empty() {
      return Ok(Self::default());
    }
    if all.len() > DIGITS as usize {
      return Err(ParseError::Range);
    }
    let digits = all.iter().fold(0, |value: u128, byte| value * 10 + u128::from(byte - b'0'));
    let scale = i128::try_from(decimals.len()).ok().zip(i128::try_from(length - all.len()).ok());
    let (decimals, zeros) = scale.ok_or(ParseError::Range)?;
    let scale = decimals - zeros - i128::from(exponent);
    if scale > i128::from(DIGITS) {
      return Err(ParseError::Range);
    }
    if let Ok(scale) = u32::try_from(scale) {
      return Ok(Self::new(negative, digits, scale));
    }
    let power = u32::try_from(-scale).ok().and_then(|power| 10u128.checked_pow(power));
    let digits = power.and_then(|power| digits.checked_mul(power)).filter(|&digits| digits < LIMIT);
    Ok(Self::new(negative, digits.ok_or(ParseError::Range)?, 0))
  }
}

/// The exponent with its letter, or nothing. A huge one becomes a large number.
fn exponent_of(text: &[u8]) -> Result<i64, ParseError> {
  let Some((_, number)) = text.split_first() else { return Ok(0) };
  let (sign, digits) = match number.split_first() {
    Some((b'-', rest)) => (-1, rest),
    Some((b'+', rest)) => (1, rest),
    _ => (1, number),
  };
  if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
    return Err(ParseError::Invalid);
  }
  let add = |value: i64, byte: &u8| value.saturating_mul(10).saturating_add(i64::from(byte - b'0'));
  Ok(sign * digits.iter().fold(0, add))
}

impl Ord for Decimal {
  fn cmp(&self, other: &Self) -> Ordering {
    let (left, right, _) = self.aligned(*other);
    match (self.negative, other.negative) {
      (false, false) => left.cmp(&right),
      (true, true) => right.cmp(&left),
      (negative, _) => {
        if negative {
          Ordering::Less
        } else {
          Ordering::Greater
        }
      }
    }
  }
}

impl PartialOrd for Decimal {
  fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
    Some(self.cmp(other))
  }
}

impl Display for Decimal {
  fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
    let sign = if self.negative { "-" } else { "" };
    let scale = self.scale as usize;
    // A zero goes before the point.
    let digits = std::format!("{:0>width$}", self.digits, width = scale + 1);
    let (whole, decimals) = digits.split_at_checked(digits.len() - scale).unwrap_or((&digits, ""));
    let point = if scale == 0 { "" } else { "." };
    write!(f, "{sign}{whole}{point}{decimals}")
  }
}

#[cfg(test)]
mod tests;
