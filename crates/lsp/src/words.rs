//! The words that mean something on their own.

use peak_bytecode::number;
use peak_bytecode::program::types;
use peak_syntax::lexer::{Lexer, TokenKind};

const KEYWORDS: [&str; 41] = [
  "as",
  "assert",
  "async",
  "await",
  "break",
  "catch",
  "const",
  "continue",
  "describe",
  "else",
  "enum",
  "export",
  "fail",
  "false",
  "fn",
  "gen",
  "for",
  "from",
  "if",
  "impl",
  "import",
  "in",
  "interface",
  "let",
  "loop",
  "match",
  "mock",
  "move",
  "native",
  "parallel",
  "private",
  "readonly",
  "record",
  "return",
  "yield",
  "static",
  "struct",
  "test",
  "true",
  "type",
  "using",
];

pub(crate) fn is_keyword(word: &str) -> bool {
  KEYWORDS.contains(&word)
}

pub(crate) fn is_basic_type(word: &str) -> bool {
  matches!(word, "bool" | "string" | "void" | "Option" | "Result" | "Self")
    || number::from_name(word) != types::EMPTY
}

/// A name that a program can give to something.
pub(crate) fn is_free_name(word: &str) -> bool {
  let token = Lexer::new(word, 0).next_token();
  let whole = token.kind == TokenKind::Identifier && token.error.is_none() && token.text == word;
  let standard = matches!(word, "this" | "_" | "Some" | "None" | "Ok" | "Err");
  whole && !standard && !is_keyword(word) && !is_basic_type(word)
}
