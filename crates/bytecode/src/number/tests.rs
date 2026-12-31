//! The checks of numbers and characters in tests/units.c.

use super::*;
use crate::text::{change_case, decode_character, encode_character};

fn exact(operator: u8, a: i64, b: i64) -> i64 {
  match operator {
    b'+' => a + b,
    b'-' => a - b,
    b'*' => a * b,
    b'/' => a / b,
    _ => a % b,
  }
}

/// Every pair of 8-bit values against the same operation in 64 bits.
#[test]
fn small_integers() {
  for kind in [types::I8, types::U8] {
    let (low, high) = (minimum(kind), maximum(kind));
    for a in low..=high {
      for b in low..=high {
        for operator in *b"+-*/%" {
          let result = operate(kind, operator, Number(a), Number(b));
          if matches!(operator, b'/' | b'%') && b == 0 {
            assert!(result.is_err());
            continue;
          }
          let expected = exact(operator, a, b);
          // The minimum has no positive counterpart.
          if operator == b'%' && a == low && b == -1 {
            continue;
          }
          assert_eq!(result.is_ok(), (low..=high).contains(&expected));
          assert!(result.is_err() || result == Ok(Number(expected)));
        }
        assert_eq!(compare(kind, b'<', Number(a), Number(b)), a < b);
        assert_eq!(compare(kind, b']', Number(a), Number(b)), a >= b);
      }
    }
  }
}

#[test]
fn integer_conversions() {
  use types::*;
  for kind in [I8, I16, I32, INTEGER, U8, U16, U32, U64] {
    for limit in [minimum(kind), maximum(kind), 0, 1] {
      let text = format(Number(limit), kind);
      assert_eq!(parse(text.as_bytes(), kind), Ok(Number(limit)));
      assert_eq!(wrap(Number(limit), kind), Number(limit));
    }
    assert_eq!(name(kind).map(from_name), Some(kind));
    assert!(widens(kind, kind));
    assert_eq!(parse(b"99999999999999999999", kind), Err(ParseError::Range));
    for bad in ["", "-", "1x", " 1", "1.5"] {
      assert_eq!(parse(bad.as_bytes(), kind), Err(ParseError::Invalid));
    }
  }
  assert!(widens(U8, I16) && !widens(I8, U64) && !widens(U64, INTEGER));
  assert_eq!(wrap(Number(300), U8), Number(44));
  assert_eq!(wrap(Number(200), I8), Number(-56));
  assert_eq!((minimum(INTEGER), maximum(INTEGER), maximum(U32)), (i64::MIN, i64::MAX, 0xFFFF_FFFF));
}

#[test]
fn reals() {
  let values = [0.1, 1.0 / 3.0, 1e21, 1.5e-7, f64::MAX, 5e-324, 123456789.125, -2.5];
  for value in values {
    let text = format(Number::from_real(value), types::F64);
    assert_eq!(parse(text.as_bytes(), types::F64), Ok(Number::from_real(value)), "{text}");
  }
  let text = |value| format(Number::from_real(value), types::F64);
  assert_eq!(text(f64::NAN), "NaN");
  assert_eq!(text(3.0), "3.0");
  assert_eq!(text(-0.0), "-0.0");
  assert_eq!(text(1e21), "1e21");
  assert_eq!(text(1.5e-7), "1.5e-7");
  assert_eq!(text(100.0), "100.0");
  assert_eq!(format(Number::from_real(f64::from(0.1f32)), types::F32), "0.1");
  let to_int = |value| convert(Number::from_real(value), types::F64, types::INTEGER);
  assert_eq!(to_int(1e30), None);
  assert_eq!(to_int(f64::NAN), None);
  assert_eq!(to_int(-3.99), Some(Number(-3)));
}

#[test]
fn characters() {
  let mut text = Vec::new();
  let mut changed = Vec::new();
  for point in 1..=0x10FFFF {
    if !valid_character(i64::from(point)) {
      continue;
    }
    text.clear();
    changed.clear();
    encode_character(point, &mut text);
    assert_eq!(decode_character(&text), (point, text.len()));
    encode_character(change_case(point, true), &mut changed);
    assert_eq!(changed.len(), text.len());
  }
  for point in [0, 0xD800, 0x110000, -1] {
    assert!(!valid_character(point));
  }
  assert_eq!((change_case(0xF1, true), change_case(0xD1, false)), (0xD1, 0xF1));
  assert_eq!(decode_character(b"\xFF"), (0xFFFD, 1));
}
