//! Splits the source into tokens.

mod literals;
#[cfg(test)]
mod tests;
mod text;
mod token;

use peak_source::Span;

pub use token::{LexError, Token, TokenKind};

const IDENTIFIER_BYTES: usize = 127;

/// Cheap to copy, which is how the parser looks ahead.
#[derive(Clone, Copy, Debug)]
pub struct Lexer<'a> {
  source: &'a str,
  /// The position of the next byte. Its length is always zero.
  cursor: Span,
  keep_comments: bool,
}

impl<'a> Lexer<'a> {
  /// The source must have less than 4 GiB.
  pub fn new(source: &'a str, file: u32) -> Self {
    let cursor = Span { line: 1, column: 1, offset: 0, length: 0, file };
    Self { source, cursor, keep_comments: false }
  }

  pub fn keeping_comments(mut self) -> Self {
    self.keep_comments = true;
    self
  }

  pub fn skipping_comments(mut self) -> Self {
    self.keep_comments = false;
    self
  }

  /// Continue at a position inside the same source.
  pub fn seek(&mut self, position: Span) {
    self.cursor = Span { length: 0, ..position };
  }

  /// The text before and after a position.
  pub(crate) fn split_at(&self, offset: u32) -> Option<(&'a str, &'a str)> {
    self.source.split_at_checked(offset as usize)
  }

  pub fn text_at(&self, span: Span) -> Option<&'a str> {
    let start = span.offset as usize;
    self.source.get(start..start.checked_add(span.length as usize)?)
  }

  fn offset(&self) -> usize {
    self.cursor.offset as usize
  }

  fn byte_at(&self, offset: usize) -> Option<u8> {
    self.source.as_bytes().get(offset).copied()
  }

  fn current(&self) -> Option<u8> {
    self.byte_at(self.offset())
  }

  fn following(&self) -> Option<u8> {
    self.byte_at(self.offset() + 1)
  }

  fn advance(&mut self) {
    let newline = self.current() == Some(b'\n');
    self.cursor.offset = self.cursor.offset.saturating_add(1);
    if newline {
      self.cursor.line = self.cursor.line.saturating_add(1);
      self.cursor.column = 1;
    } else {
      self.cursor.column = self.cursor.column.saturating_add(1);
    }
  }

  fn at_comment(&self) -> bool {
    self.current() == Some(b'/') && matches!(self.following(), Some(b'/' | b'*'))
  }

  /// Goes to the end of a comment. False if it needs a `*/` and has none, and
  /// then it goes to the end of the file.
  fn skip_comment(&mut self) -> bool {
    if self.following() == Some(b'/') {
      self.skip_line();
      return true;
    }
    self.advance();
    self.advance();
    while let Some(c) = self.current() {
      self.advance();
      if c == b'*' && self.current() == Some(b'/') {
        self.advance();
        return true;
      }
    }
    false
  }

  fn skip_line(&mut self) {
    while self.current().is_some_and(|c| c != b'\n') {
      self.advance();
    }
  }

  fn skip_blank(&mut self) {
    loop {
      // The spaces of C, which include the vertical tab.
      while matches!(self.current(), Some(b' ' | b'\t'..=b'\r')) {
        self.advance();
      }
      if self.keep_comments || !self.at_comment() {
        return;
      }
      let start = self.cursor;
      if !self.skip_comment() {
        // The next token is the error.
        self.cursor = start;
        return;
      }
    }
  }

  fn finish(&self, token: &mut Token<'a>) {
    token.span.length = self.cursor.offset.saturating_sub(token.span.offset);
  }

  fn set_text(&self, token: &mut Token<'a>, start: usize, end: usize) {
    match self.source.get(start..end) {
      Some(text) => token.text = text,
      None => invalid(token, "C006", "Unexpected character"),
    }
  }

  /// The next token. After a wrong one, the lexer goes on with the code that
  /// follows it.
  pub fn next_or_skip(&mut self) -> Token<'a> {
    let token = self.next_token();
    if token.error.is_none() {
      return token;
    }
    let quote = match token.kind {
      TokenKind::Text => b'"',
      TokenKind::LongText => b'`',
      _ => {
        // Some wrong characters are not read.
        if self.cursor.offset <= token.span.offset {
          self.advance();
        }
        return token;
      }
    };
    while let Some(c) = self.current().filter(|&c| c != b'\n' || quote == b'`') {
      self.advance();
      if c == b'\\' && self.current().is_some_and(|c| c != b'\n') {
        self.advance();
      } else if c == quote {
        break;
      }
    }
    token
  }

  pub fn next_token(&mut self) -> Token<'a> {
    self.skip_blank();
    let mut token = Token { kind: TokenKind::Eof, span: self.cursor, text: "", error: None };
    let Some(current) = self.current() else {
      return token;
    };
    if self.at_comment() {
      self.comment(&mut token);
      return token;
    }
    let label = current == b'\'';
    if label {
      if let Some((point, size)) = self.quoted_character() {
        self.character(&mut token, point, size);
        return token;
      }
      self.advance();
    }
    match self.current() {
      Some(c) if c.is_ascii_alphabetic() || c == b'_' => self.name(&mut token, label),
      _ if label => {
        token.kind = TokenKind::Unknown;
        self.finish(&mut token);
        invalid(&mut token, "C007", "Expected a character or a loop label after apostrophe");
      }
      Some(c) if c.is_ascii_digit() => self.number(&mut token),
      Some(b'"' | b'`') => self.quoted_text(&mut token),
      _ => self.punctuation(&mut token),
    }
    token
  }

  fn comment(&mut self, token: &mut Token<'a>) {
    token.kind = TokenKind::Comment;
    if self.following() == Some(b'*') {
      if self.skip_comment() {
        self.finish(token);
        self.set_text(token, token.span.offset as usize, self.offset());
      } else {
        token.span.length = 2;
        invalid(token, "C008", "This comment has no closing */");
      }
      return;
    }
    while self.current().is_some_and(|c| c != b'\n' && c != b'\r') {
      self.advance();
    }
    self.finish(token);
    self.set_text(token, token.span.offset as usize, self.offset());
  }

  fn name(&mut self, token: &mut Token<'a>, label: bool) {
    token.kind = if label { TokenKind::Label } else { TokenKind::Identifier };
    let start = self.offset();
    while self.current().is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_') {
      if self.offset() - start == IDENTIFIER_BYTES {
        invalid(token, "C002", "Identifier too long");
        return;
      }
      self.advance();
    }
    self.finish(token);
    self.set_text(token, start, self.offset());
  }

  fn punctuation(&mut self, token: &mut Token<'a>) {
    let Some(mut kind) = self.current().and_then(TokenKind::single) else {
      token.kind = TokenKind::Unknown;
      invalid(token, "C006", "Unexpected character");
      return;
    };
    self.advance();
    let next = self.current();
    let assigned = if next == Some(b'=') { with_assign(kind) } else { None };
    let joined = match (kind, next) {
      (TokenKind::Dot, Some(b'.')) => Some((TokenKind::Range, TokenKind::RangeInclusive)),
      (TokenKind::Ampersand, Some(b'&')) => Some((TokenKind::And, TokenKind::And)),
      (TokenKind::Pipe, Some(b'|')) => Some((TokenKind::Or, TokenKind::Or)),
      (TokenKind::Less, Some(b'<')) => Some((TokenKind::ShiftLeft, TokenKind::ShiftLeftAssign)),
      (TokenKind::Minus, Some(b'>')) => Some((TokenKind::Arrow, TokenKind::Arrow)),
      (TokenKind::Assign, Some(b'>')) => Some((TokenKind::FatArrow, TokenKind::FatArrow)),
      _ => None,
    };
    if let Some((two, three)) = joined {
      kind = two;
      self.advance();
      // Only ..=, ... and <<= have a third character.
      if two != three && self.current() == Some(b'=') {
        kind = three;
        self.advance();
      } else if kind == TokenKind::Range && self.current() == Some(b'.') {
        kind = TokenKind::Spread;
        self.advance();
      }
    } else if let Some(assigned) = assigned {
      kind = assigned;
      self.advance();
    }
    token.kind = kind;
    self.finish(token);
  }
}

fn with_assign(kind: TokenKind) -> Option<TokenKind> {
  use TokenKind as K;
  Some(match kind {
    K::Plus => K::AddAssign,
    K::Minus => K::SubtractAssign,
    K::Star => K::MultiplyAssign,
    K::Slash => K::DivideAssign,
    K::Percent => K::RemainderAssign,
    K::Ampersand => K::AndAssign,
    K::Pipe => K::OrAssign,
    K::Caret => K::XorAssign,
    K::Assign => K::Equal,
    K::Bang => K::Different,
    K::Less => K::LessEqual,
    K::Greater => K::GreaterEqual,
    _ => return None,
  })
}

fn invalid(token: &mut Token<'_>, code: &'static str, message: &'static str) {
  token.error = Some(LexError { code, message });
}

/// Tells type arguments from a comparison. The lexer is after a `<`. Returns the
/// token that follows the matching `>`. A dot is only part of a type after the
/// name of an imported module.
pub fn closes_types<'a>(mut lexer: Lexer<'a>, is_module: impl Fn(&str) -> bool) -> Option<Token<'a>> {
  use TokenKind as K;
  let mut depth = 1usize;
  let mut before = "";
  while depth > 0 {
    let next = lexer.next_token();
    if next.error.is_some() {
      return None;
    }
    match next.kind {
      K::Dot if is_module(before) => {}
      K::Less => depth += 1,
      K::Greater => depth -= 1,
      K::Identifier | K::Integer(_) | K::Comma | K::OpenBracket | K::CloseBracket => {}
      K::OpenParen | K::CloseParen | K::Arrow | K::Bang => {}
      _ => return None,
    }
    before = next.text;
  }
  Some(lexer.next_token())
}
