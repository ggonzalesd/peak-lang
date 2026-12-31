//! The text of a number and the number of a text, equal to what printf and
//! strtod give in the C.

use super::{Number, fits, is_float};
use crate::program::{Type, types};

/// The text of a number. It reads back as the same number.
pub fn format(value: Number, kind: Type) -> String {
  if kind == types::U64 {
    return value.0.cast_unsigned().to_string();
  }
  if !is_float(kind) {
    return value.0.to_string();
  }
  let real = value.real();
  if real.is_nan() {
    return "NaN".into();
  }
  if real.is_infinite() {
    return if real > 0.0 { "inf" } else { "-inf" }.into();
  }
  // Use the fewest digits that read back as the same number.
  let (mut digits, limit) = if kind == types::F32 { (6, 9) } else { (15, 17) };
  loop {
    let text = general(real, digits);
    let back = if kind == types::F32 { text.parse::<f32>().map(f64::from) } else { text.parse::<f64>() };
    if back == Ok(real) || digits == limit {
      return finish(text);
    }
    digits += 1;
  }
}

/// The `%.*g` of printf, but the exponent has no plus sign or leading zeros.
fn general(value: f64, precision: usize) -> String {
  if value == 0.0 {
    return if value.is_sign_negative() { "-0" } else { "0" }.into();
  }
  let scientific = std::format!("{value:.*e}", precision - 1);
  let Some((mantissa, exponent)) = scientific.split_once('e') else { return scientific };
  // The exponent of a finite double is small.
  let power = exponent.parse::<i64>().unwrap_or(0);
  let precision = precision as i64;
  if power < -4 || power >= precision {
    return std::format!("{}e{power}", trim(mantissa));
  }
  let decimals = usize::try_from(precision - 1 - power).unwrap_or(0);
  trim(&std::format!("{value:.decimals$}")).into()
}

fn trim(digits: &str) -> &str {
  if digits.contains('.') { digits.trim_end_matches('0').trim_end_matches('.') } else { digits }
}

fn finish(mut text: String) -> String {
  if !text.contains(['.', 'e']) {
    text.push_str(".0");
  }
  text
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
  Invalid,
  Range,
}

fn digits(text: &[u8]) -> usize {
  text.iter().take_while(|byte| byte.is_ascii_digit()).count()
}

/// The text after one or more digits.
fn after_digits(text: &[u8]) -> Option<&[u8]> {
  match digits(text) {
    0 => None,
    count => text.get(count..),
  }
}

fn valid_real(text: &[u8]) -> bool {
  let text = text.strip_prefix(b"-").unwrap_or(text);
  let Some(mut rest) = after_digits(text) else { return false };
  if let Some(fraction) = rest.strip_prefix(b".") {
    let Some(end) = after_digits(fraction) else { return false };
    rest = end;
  }
  if let [b'e' | b'E', exponent @ ..] = rest {
    let exponent = match exponent {
      [b'-' | b'+', digits @ ..] => digits,
      _ => exponent,
    };
    let Some(end) = after_digits(exponent) else { return false };
    rest = end;
  }
  rest.is_empty()
}

pub fn parse(text: &[u8], kind: Type) -> Result<Number, ParseError> {
  if is_float(kind) {
    return parse_real(text, kind);
  }
  let negative = text.first() == Some(&b'-');
  let text = text.get(usize::from(negative)..).unwrap_or_default();
  if text.is_empty() || digits(text) != text.len() {
    return Err(ParseError::Invalid);
  }
  let value =
    text.iter().try_fold(0u64, |value, &byte| value.checked_mul(10)?.checked_add(u64::from(byte - b'0')));
  let value = value.filter(|&value| !negative || value <= 1 << 63).ok_or(ParseError::Range)?;
  let number = if negative { 0u64.wrapping_sub(value) } else { value }.cast_signed();
  let large = !negative && value > i64::MAX.cast_unsigned();
  if fits(number, large, kind) { Ok(Number(number)) } else { Err(ParseError::Range) }
}

fn parse_real(text: &[u8], kind: Type) -> Result<Number, ParseError> {
  if !valid_real(text) {
    return Err(ParseError::Invalid);
  }
  let text = std::str::from_utf8(text).map_err(|_| ParseError::Invalid)?;
  let real = if kind == types::F32 { text.parse::<f32>().map(f64::from) } else { text.parse::<f64>() };
  let real = real.map_err(|_| ParseError::Invalid)?;
  if real.is_finite() { Ok(Number::from_real(real)) } else { Err(ParseError::Range) }
}
