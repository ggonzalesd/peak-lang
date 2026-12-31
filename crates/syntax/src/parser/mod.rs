//! The state of the parser and how it reads tokens.

mod blocks;
mod expressions;
mod functions;
mod imports;
mod items;
mod names;
mod patterns;
mod primary;
mod statements;
mod texts;
mod types;

use std::collections::HashSet;

use peak_source::{Diagnostic, Result, Span};

pub(crate) use imports::scan_imports;
pub(crate) use items::parse;

use crate::ast::{Name, Text};
use crate::error;
use crate::lexer::{Lexer, Token, TokenKind};

/// Blocks and type arguments inside each other.
const MAX_BLOCKS: u32 = 64;
/// `Option` and `Result` inside each other.
const MAX_TAGS: u32 = 8;

struct Parser<'a> {
  lexer: Lexer<'a>,
  current: Token<'a>,
  lookahead: Option<Token<'a>>,
  nesting: u32,
  block_depth: u32,
  shape_depth: u32,
  annotation_depth: u32,
  /// A struct name before a brace starts a literal. Other names leave the brace
  /// to the enclosing if, for, match or catch.
  structs: HashSet<Text>,
}

impl<'a> Parser<'a> {
  /// The current token is empty until the first `advance`.
  fn new(source: &'a str, file: u32, structs: HashSet<Text>) -> Self {
    let lexer = Lexer::new(source, file);
    let current = Token { kind: TokenKind::Eof, span: Span::default(), text: "", error: None };
    Self {
      lexer,
      current,
      lookahead: None,
      nesting: 0,
      block_depth: 0,
      shape_depth: 0,
      annotation_depth: 0,
      structs,
    }
  }

  fn peek(&mut self) -> Token<'a> {
    match self.lookahead {
      Some(token) => token,
      None => {
        let token = self.lexer.next_token();
        self.lookahead = Some(token);
        token
      }
    }
  }

  fn peek_kind(&mut self) -> TokenKind {
    self.peek().kind
  }

  fn advance(&mut self) -> Result<()> {
    self.current = match self.lookahead.take() {
      Some(token) => token,
      None => self.lexer.next_token(),
    };
    match self.current.error {
      Some(problem) => Err(self.fail(problem.code, problem.message)),
      None => Ok(()),
    }
  }

  /// An error at the current token.
  fn fail(&self, code: &'static str, message: impl Into<String>) -> Box<Diagnostic> {
    error(self.current.span, code, message)
  }

  fn at(&self, kind: TokenKind) -> bool {
    self.current.kind == kind
  }

  fn take(&mut self, kind: TokenKind) -> Result<bool> {
    let found = self.at(kind);
    if found {
      self.advance()?;
    }
    Ok(found)
  }

  fn expect(&mut self, kind: TokenKind) -> Result<()> {
    if self.take(kind)? { Ok(()) } else { Err(self.fail("C100", format!("Expected '{}'", symbol(kind)))) }
  }

  fn word(&self, word: &str) -> bool {
    self.current.is_word(word)
  }

  fn keyword(&mut self, expected: &str) -> Result<()> {
    if !self.word(expected) {
      return Err(self.fail("C102", format!("Expected '{expected}'")));
    }
    self.advance()
  }

  /// Takes the current token as a name, whatever it is.
  fn take_name(&mut self) -> Result<Name> {
    let text = Text::from(self.current.text);
    let span = self.current.span;
    self.advance()?;
    Ok(Name { text, span, after: self.current.span })
  }

  fn identifier(&mut self) -> Result<Name> {
    if !self.at(TokenKind::Identifier) {
      return Err(self.fail("C101", "Expected an identifier"));
    }
    self.take_name()
  }

  fn enter_block(&mut self) -> Result<()> {
    self.block_depth += 1;
    if self.block_depth > MAX_BLOCKS {
      return Err(self.fail("C106", "Block nesting limit exceeded"));
    }
    Ok(())
  }
}

/// The character of a punctuation that the grammar can require.
fn symbol(kind: TokenKind) -> char {
  use TokenKind as K;
  match kind {
    K::OpenBrace => '{',
    K::CloseBrace => '}',
    K::OpenParen => '(',
    K::CloseParen => ')',
    K::CloseBracket => ']',
    K::OpenBracket => '[',
    K::Semicolon => ';',
    K::Comma => ',',
    K::Colon => ':',
    K::Less => '<',
    K::Greater => '>',
    K::Assign => '=',
    _ => '?',
  }
}
