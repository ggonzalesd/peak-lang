//! The state of the parser and how it reads tokens.

mod bindings;
mod blocks;
mod decorators;
mod expressions;
mod externs;
mod functions;
mod imports;
mod items;
mod macros;
mod names;
mod patterns;
mod primary;
mod recipes;
mod recovery;
mod statements;
mod texts;
mod types;

use std::collections::HashSet;

use peak_source::{Diagnostic, Result, Span, clip};

pub use bindings::skip_binding;
pub(crate) use decorators::WHERE;
pub(crate) use imports::scan_imports;
pub(crate) use items::parse;
pub(crate) use macros::part_name;

use crate::ast::{Name, Text};
use crate::error;
use crate::foreign;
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
  /// Open braces before the current token.
  braces: u32,
  /// Open parentheses and brackets before the current token.
  groups: u32,
  /// The line where the token before the current one ends.
  last_line: u32,
  /// The offset where that token ends.
  last_end: u32,
  /// That token, if it has one line.
  last_span: Option<Span>,
  /// The code is inside a text. Its errors end the whole text.
  embedded: bool,
  /// The errors before the current statement.
  errors: Vec<Diagnostic>,
  /// A struct name before a brace starts a literal. Other names leave the brace
  /// to the enclosing if, for, match or catch.
  structs: HashSet<Text>,
  /// The names of whole modules. `math.pow` is one token after an import of
  /// `math`.
  spaces: HashSet<Text>,
  /// The names of those modules that the file uses.
  used: Vec<Name>,
  /// The last token that was read is a dot, so the next name is a member.
  after_dot: bool,
  /// See `Source::open_end`.
  open_end: bool,
}

impl<'a> Parser<'a> {
  /// The current token is empty until the first `advance`.
  fn new(source: &'a str, file: u32, structs: HashSet<Text>, spaces: HashSet<Text>) -> Self {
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
      braces: 0,
      groups: 0,
      last_line: 0,
      last_end: 0,
      last_span: None,
      embedded: false,
      errors: Vec::new(),
      structs,
      spaces,
      used: Vec::new(),
      after_dot: false,
      open_end: false,
    }
  }

  /// The next token, where `math.pow` is one name.
  fn read(&mut self) -> Token<'a> {
    let mut token = self.lexer.next_or_skip();
    let member = std::mem::replace(&mut self.after_dot, token.kind == TokenKind::Dot);
    if member || token.kind != TokenKind::Identifier || !self.spaces.contains(token.text) {
      return token;
    }
    let mut ahead = self.lexer;
    let (dot, name) = (ahead.next_token(), ahead.next_token());
    let length = token.span.length + 1 + name.span.length;
    let together = name.span.offset == token.span.offset + token.span.length + 1;
    if dot.kind == TokenKind::Dot
      && name.kind == TokenKind::Identifier
      && together
      && let Some(text) = self.lexer.text_at(Span { length, ..token.span })
    {
      self.lexer = ahead;
      token.span.length = length;
      token.text = text;
    }
    token
  }

  fn peek(&mut self) -> Token<'a> {
    match self.lookahead {
      Some(token) => token,
      None => {
        let token = self.read();
        self.lookahead = Some(token);
        token
      }
    }
  }

  fn peek_kind(&mut self) -> TokenKind {
    self.peek().kind
  }

  fn advance(&mut self) -> Result<()> {
    let last = self.current;
    self.last_line = last.span.line;
    self.last_end = last.span.offset + last.span.length;
    self.last_span = (last.kind != TokenKind::LongText).then_some(last.span);
    match last.kind {
      TokenKind::OpenBrace => self.braces += 1,
      TokenKind::CloseBrace => self.braces = self.braces.saturating_sub(1),
      TokenKind::OpenParen | TokenKind::OpenBracket => self.groups += 1,
      TokenKind::CloseParen | TokenKind::CloseBracket => self.groups = self.groups.saturating_sub(1),
      TokenKind::LongText => self.last_line += last.text.matches('\n').count() as u32,
      _ => {}
    }
    self.current = match self.lookahead.take() {
      Some(token) => token,
      None => self.read(),
    };
    match self.current.error {
      Some(problem) => Err(self.fail(problem.code, problem.message)),
      None => Ok(()),
    }
  }

  fn fail(&self, code: &'static str, message: impl Into<String>) -> Box<Diagnostic> {
    error(self.current.span, code, message)
  }

  /// An error that also says what is in that place.
  fn missing(&self, code: &'static str, expected: &str) -> Box<Diagnostic> {
    if let Some(problem) = self.foreign(code, expected) {
      return problem;
    }
    let token = &self.current;
    let found = match token.kind {
      TokenKind::Eof => "the end of the file".to_owned(),
      TokenKind::Text | TokenKind::LongText => "a text".to_owned(),
      _ => format!("'{}'", clip(self.lexer.text_at(token.span).unwrap_or(token.text), 40)),
    };
    self.fail(code, format!("{expected}, found {found}"))
  }

  /// The same place in another language has a word or a symbol with a meaning.
  fn foreign(&self, code: &'static str, expected: &str) -> Option<Box<Diagnostic>> {
    let here = self.current.span;
    let (before, rest) = self.lexer.split_at(here.offset)?;
    let symbol = match code {
      "C104" => foreign::operand(before, rest),
      "C213" => foreign::type_symbol(before, rest),
      "C100" if expected == "Expected ';'" => foreign::ending(before, rest),
      _ => None,
    };
    if let Some(message) = symbol {
      return Some(self.fail(code, message));
    }
    if code != "C100" || here.line > self.last_line {
      return None;
    }
    let last = self.last_span?;
    let word = self.lexer.text_at(last)?;
    if matches!(word, "let" | "const") && expected == "Expected ')'" {
      let message = "Write 'for i in 0..10 { ... }' or 'for x in list { ... }'";
      return Some(crate::error(last, code, message));
    }
    // `default impl` and `import "module" as name` are of Peak.
    let exported = self.lexer.split_at(last.offset)?.0.trim_end().ends_with("export");
    if word.starts_with('"') || (word == "default" && !exported) {
      return None;
    }
    if let Some(message) = foreign::start(word) {
      return Some(crate::error(last, code, message));
    }
    foreign::middle(self.lexer.text_at(here)?).map(|message| self.fail(code, message))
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
    if self.take(kind)? { Ok(()) } else { Err(self.missing("C100", &format!("Expected '{}'", symbol(kind)))) }
  }

  fn word(&self, word: &str) -> bool {
    self.current.is_word(word)
  }

  fn keyword(&mut self, expected: &str) -> Result<()> {
    if !self.word(expected) {
      return Err(self.missing("C102", &format!("Expected '{expected}'")));
    }
    self.advance()
  }

  /// Takes the current token as a name, whatever it is.
  /// The span of `math.pow` is the one of `pow`.
  fn take_name(&mut self) -> Result<Name> {
    let text = Text::from(self.current.text);
    let mut span = self.current.span;
    let qualified = self.is_qualified();
    if qualified && let Some((space, _)) = text.split_once('.') {
      let before = space.len() as u32 + 1;
      span = Span {
        offset: span.offset + before,
        column: span.column + before,
        length: span.length - before,
        ..span
      };
    }
    self.advance()?;
    let name = Name { text, span, after: self.current.span };
    if qualified {
      self.used.push(name.clone());
    }
    Ok(name)
  }

  /// The current name is the one of a module and one of its names.
  fn is_qualified(&self) -> bool {
    self.at(TokenKind::Identifier) && self.current.text.contains('.')
  }

  /// A name without a module before it, such as the ones that are declared.
  fn identifier(&mut self) -> Result<Name> {
    if !self.at(TokenKind::Identifier) || self.is_qualified() {
      return Err(self.missing("C101", "Expected an identifier"));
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
