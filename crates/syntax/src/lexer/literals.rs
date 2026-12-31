//! Numbers and characters.

use super::{Lexer, Token, TokenKind, invalid};

/// Digits of the integer part.
const DIGITS: usize = 127;
/// Every character of a number without its separators and prefix.
const NUMBER_BYTES: usize = 130;

/// Why the digits of a number are wrong.
enum Bad {
  Syntax,
  Range,
}

impl<'a> Lexer<'a> {
  pub(super) fn number(&mut self, token: &mut Token<'a>) {
    token.kind = TokenKind::Integer(0);
    let bad = self.literal(token).err();
    if bad.is_some() {
      while self.current().is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_') {
        self.advance();
      }
    }
    self.finish(token);
    match bad {
      Some(Bad::Range) => invalid(token, "C003", "Integer out of range"),
      Some(Bad::Syntax) => invalid(token, "C003", "Invalid number"),
      None => {}
    }
  }

  fn literal(&mut self, token: &mut Token<'a>) -> Result<(), Bad> {
    let base = match (self.current(), self.following()) {
      (Some(b'0'), Some(b'x')) => 16,
      (Some(b'0'), Some(b'b')) => 2,
      (Some(b'0'), Some(b'o')) => 8,
      _ => 10,
    };
    if base != 10 {
      self.advance();
      self.advance();
    }
    let mut text = String::new();
    self.digits(base, &mut text)?;
    let mut real = false;
    if base == 10 && self.current() == Some(b'.') && self.following().is_some_and(|c| c.is_ascii_digit()) {
      real = true;
      token.kind = TokenKind::Float(0.0);
      push(&mut text, '.')?;
      self.advance();
      self.digits(10, &mut text)?;
    }
    if base == 10 && matches!(self.current(), Some(b'e' | b'E')) {
      real = true;
      token.kind = TokenKind::Float(0.0);
      push(&mut text, 'e')?;
      self.advance();
      if let Some(sign @ (b'-' | b'+')) = self.current() {
        push(&mut text, char::from(sign))?;
        self.advance();
      }
      self.digits(10, &mut text)?;
      if self.current().is_some_and(|c| c.is_ascii_alphabetic()) {
        return Err(Bad::Syntax);
      }
    }
    if real {
      let value: f64 = text.parse().map_err(|_| Bad::Syntax)?;
      if !value.is_finite() {
        return Err(Bad::Syntax);
      }
      token.kind = TokenKind::Float(value);
    } else {
      // Only digits of the base are left, so it can only be too large.
      token.kind = TokenKind::Integer(u64::from_str_radix(&text, base).map_err(|_| Bad::Range)?);
    }
    Ok(())
  }

  /// Copies digits without their separators. Each `_` needs a digit on both
  /// sides.
  fn digits(&mut self, base: u32, text: &mut String) -> Result<(), Bad> {
    let start = text.len();
    while let Some(c) = self.current().filter(|c| c.is_ascii_alphanumeric() || *c == b'_') {
      let c = char::from(c.to_ascii_lowercase());
      if c == '_' {
        if text.len() == start || !self.following().is_some_and(|next| next.is_ascii_hexdigit()) {
          return Err(Bad::Syntax);
        }
      } else {
        if base == 10 && c == 'e' && text.len() > start {
          return Ok(());
        }
        if !c.is_digit(base) || text.len() == DIGITS {
          return Err(Bad::Syntax);
        }
        push(text, c)?;
      }
      self.advance();
    }
    if text.len() > start { Ok(()) } else { Err(Bad::Syntax) }
  }

  /// Reads `{1F600}` after `\u`. Returns the character.
  pub(super) fn unicode(&mut self) -> Option<char> {
    self.advance();
    if self.current() != Some(b'{') {
      return None;
    }
    self.advance();
    let mut point = 0;
    let mut digits = 0;
    while digits < 6 {
      let Some(digit) = self.current().and_then(|c| char::from(c).to_digit(16)) else {
        break;
      };
      point = point * 16 + digit;
      digits += 1;
      self.advance();
    }
    if self.current() != Some(b'}') || digits == 0 {
      return None;
    }
    let character = char::from_u32(point).filter(|c| *c != '\0')?;
    self.advance();
    Some(character)
  }

  /// A quoted character, unlike a loop label, has a closing apostrophe. Returns
  /// the first character after the apostrophe and its size.
  pub(super) fn quoted_character(&self) -> Option<(char, usize)> {
    let start = self.offset() + 1;
    let first = self.source.get(start..)?.chars().next()?;
    let size = first.len_utf8();
    let closed = first != '\'' && first != '\0' && self.byte_at(start + size) == Some(b'\'');
    (first == '\\' || closed).then_some((first, size))
  }

  pub(super) fn character(&mut self, token: &mut Token<'a>, first: char, size: usize) {
    self.advance();
    let value = if self.current() == Some(b'\\') {
      self.advance();
      self.escaped_character()
    } else {
      for _ in 0..size {
        self.advance();
      }
      (first >= ' ').then_some(first)
    };
    let closed = value.is_some() && self.current() == Some(b'\'');
    if closed {
      self.advance();
    }
    self.finish(token);
    // The value of a wrong token is never read.
    token.kind = TokenKind::Character(value.unwrap_or(char::REPLACEMENT_CHARACTER));
    if !closed {
      invalid(token, "C005", "Invalid character or unsupported escape");
    }
  }

  fn escaped_character(&mut self) -> Option<char> {
    let value = match self.current()? {
      b'u' => return self.unicode(),
      b'n' => '\n',
      b'r' => '\r',
      b't' => '\t',
      name @ (b'"' | b'\\' | b'{' | b'}' | b'\'') => char::from(name),
      _ => return None,
    };
    self.advance();
    Some(value)
  }
}

/// The C wrote past its buffer with longer numbers, so they are invalid.
fn push(text: &mut String, c: char) -> Result<(), Bad> {
  if text.len() >= NUMBER_BYTES {
    return Err(Bad::Syntax);
  }
  text.push(c);
  Ok(())
}
