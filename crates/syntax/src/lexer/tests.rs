//! Tests of the lexer.

use super::{Lexer, Token, TokenKind, closes_types};

fn first(source: &str) -> Token<'_> {
  Lexer::new(source, 0).next_token()
}

fn problem(source: &str) -> (&'static str, &'static str, u32, u32) {
  let token = first(source);
  let error = token.error.expect("an error");
  (error.code, error.message, token.span.column, token.span.length)
}

#[test]
fn numbers() {
  assert_eq!(first("1_000").kind, TokenKind::Integer(1000));
  assert_eq!(first("0xfF").kind, TokenKind::Integer(255));
  assert_eq!(first("0b101").kind, TokenKind::Integer(5));
  assert_eq!(first("1.5e+3").kind, TokenKind::Float(1500.0));
  assert_eq!(first("18446744073709551615").kind, TokenKind::Integer(u64::MAX));
  assert_eq!(problem("18446744073709551616"), ("C003", "Integer out of range", 1, 20));
  assert_eq!(problem("1__0"), ("C003", "Invalid number", 1, 4));
  assert_eq!(problem("1e999"), ("C003", "Invalid number", 1, 5));
  assert_eq!(problem("12ab"), ("C003", "Invalid number", 1, 4));
}

#[test]
fn long_numbers_do_not_overflow() {
  let whole = "1".repeat(127);
  assert!(first(&format!("{whole}.55")).error.is_none());
  assert_eq!(first(&format!("{whole}.5555")).error.map(|e| e.code), Some("C003"));
  assert_eq!(first(&format!("{whole}1")).error.map(|e| e.code), Some("C003"));
}

#[test]
fn characters_and_labels() {
  assert_eq!(first("'a'").kind, TokenKind::Character('a'));
  assert_eq!(first("'ñ'").kind, TokenKind::Character('ñ'));
  assert_eq!(first(r"'\u{1F600}'").kind, TokenKind::Character('😀'));
  assert_eq!((first("'outer").kind, first("'outer").text), (TokenKind::Label, "outer"));
  assert_eq!(problem(r"'\u{0}'").0, "C005");
  assert_eq!(problem("' ").0, "C007");
}

#[test]
fn texts() {
  assert_eq!(first(r#""a {f("}")} b""#).text, r#"a {f("}")} b"#);
  assert_eq!(first("`${'`'}`").text, "${'`'}");
  assert_eq!(problem("\"abc"), ("C004", "Unterminated string", 1, 4));
  assert_eq!(problem("`abc\n\n"), ("C004", "This text has no closing `", 1, 1));
  assert_eq!(problem("\"a\\q\"").2, 3);
  let deep = "\"{".repeat(40);
  assert_eq!(problem(&deep).0, "C106");
}

#[test]
fn generics_or_comparison() {
  let after = |source| closes_types(Lexer::new(source, 0), |name| name == "math").map(|token| token.kind);
  assert_eq!(after("int, List<int>>("), Some(TokenKind::OpenParen));
  assert_eq!(after("b + 1"), None);
}

#[test]
fn comments() {
  assert_eq!(first("/* a\n * b **/ // c\n /**/ 5").kind, TokenKind::Integer(5));
  assert_eq!(problem(" /* a"), ("C008", "This comment has no closing */", 2, 2));
  assert_eq!(problem("/*/"), ("C008", "This comment has no closing */", 1, 2));
  let mut lexer = Lexer::new("/* a\nb */ c", 0).keeping_comments();
  assert_eq!(lexer.next_token().text, "/* a\nb */");
  assert_eq!((lexer.next_token().span.line, lexer.next_token().kind), (2, TokenKind::Eof));
  assert_eq!(first(r#""{a /* } */}""#).text, "{a /* } */}");
  assert_eq!(first("`${a /* `\n */}`").text, "${a /* `\n */}");
  assert_eq!(problem("\"{a /*\n*/}\"").0, "C004");
  assert_eq!(problem("`${a /* }`").0, "C008");
}
