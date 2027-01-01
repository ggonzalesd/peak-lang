//! Every case comes from the `decimal` of Python, with 400 digits and one final
//! rounding.

use super::*;

const CASES: &str = include_str!("cases.txt");

fn read(text: &str) -> Decimal {
  Decimal::parse(text.as_bytes()).unwrap_or_else(|problem| panic!("{text}: {problem:?}"))
}

#[test]
fn operates_as_python() {
  for case in CASES.lines() {
    let [left, operator, right, _, result] = *case.splitn(5, ' ').collect::<Vec<_>>() else {
      panic!("{case}");
    };
    let (left, right) = (read(left), read(right));
    let found = if operator == "<" {
      (left < right).to_string()
    } else {
      left.operate(operator.as_bytes()[0], right).map_or_else(str::to_owned, |value| value.to_string())
    };
    assert_eq!(found, result, "{case}");
  }
}

#[test]
fn a_text_has_one_form() {
  for (text, expected) in [
    ("0", "0"),
    ("-0.00", "0"),
    ("19.90", "19.9"),
    ("007.5", "7.5"),
    ("1e3", "1000"),
    ("-1.5E-3", "-0.0015"),
    ("12.50e+1", "125"),
    ("1e37", "10000000000000000000000000000000000000"),
    ("1e-38", "0.00000000000000000000000000000000000001"),
    ("99999999999999999999999999999999999999", "99999999999999999999999999999999999999"),
  ] {
    assert_eq!(read(text).to_string(), expected);
    assert_eq!(read(expected), read(text));
  }
}

#[test]
fn what_does_not_fit_is_an_error() {
  for text in ["", "-", ".5", "5.", "1.2.3", "+1", "1e", "1e+", "1 ", "0x1", "NaN", "inf", "--1", "1_0"] {
    assert_eq!(Decimal::parse(text.as_bytes()), Err(ParseError::Invalid), "{text}");
  }
  let long = "1".repeat(39);
  for text in [&*long, "1e38", "1e-39", "1e99999999999999999999999", "1e-99999999999999999999999"] {
    assert_eq!(Decimal::parse(text.as_bytes()), Err(ParseError::Range), "{text}");
  }
}

#[test]
fn loses_its_decimals_as_an_integer() {
  assert_eq!(read("2.99").whole(), Some(2));
  assert_eq!(read("-2.99").whole(), Some(-2));
  assert_eq!(read("0.00000000000000000000000000000000000001").whole(), Some(0));
}
