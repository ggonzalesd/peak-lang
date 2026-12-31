//! Texts between double quotes or backticks.

use peak_source::Span;

use super::{LexError, Lexer, Token, TokenKind, invalid};

const NESTING: u32 = 32;

/// An error inside a text, with its span if it is not the one of the token.
struct Failure {
  error: LexError,
  span: Option<Span>,
}

impl<'a> Lexer<'a> {
  pub(super) fn quoted_text(&mut self, token: &mut Token<'a>) {
    token.kind = if self.current() == Some(b'"') { TokenKind::Text } else { TokenKind::LongText };
    let start = self.offset() + 1;
    if let Err(failure) = self.scan_text(0) {
      match failure.span {
        Some(span) => token.span = span,
        None => self.finish(token),
      }
      invalid(token, failure.error.code, failure.error.message);
      return;
    }
    self.finish(token);
    self.set_text(token, start, self.offset().saturating_sub(1));
  }

  /// Finds the closing quote. Interpolated expressions can contain texts. They
  /// start with `{` between double quotes and with `${` between backticks.
  fn scan_text(&mut self, nesting: u32) -> Result<(), Failure> {
    if nesting > NESTING {
      return Err(failure("C106", "String nesting limit exceeded", None));
    }
    let start = self.cursor;
    let quote = self.current();
    let long = quote == Some(b'`');
    let mut braces = 0usize;
    self.advance();
    while braces > 0 || self.current() != quote {
      let c = match self.current() {
        Some(c) if long || (c != b'\n' && c != b'\r') => c,
        // Not all the lines until the end of the file.
        _ if long => {
          return Err(failure("C004", "This text has no closing `", Some(Span { length: 1, ..start })));
        }
        _ => return Err(failure("C004", "Unterminated string", None)),
      };
      if braces > 0 {
        if c == b'"' || c == b'`' {
          self.scan_text(nesting + 1)?;
          continue;
        }
        if c == b'\'' {
          self.skip_character();
          continue;
        }
        if self.at_comment() {
          let start = self.cursor;
          if !self.skip_comment() {
            let span = Some(Span { length: 2, ..start });
            return Err(failure("C008", "This comment has no closing */", span));
          }
          if !long && self.cursor.line > start.line {
            self.cursor = start;
            return Err(failure("C004", "Unterminated string", None));
          }
          continue;
        }
      }
      let position = self.cursor;
      let mut c = Some(c);
      if c == Some(b'\\') && braces == 0 {
        self.advance();
        let unicode = self.current() == Some(b'u');
        if unicode && self.unicode().is_some() {
          continue;
        }
        let escapes: &[u8] = if long { b"nrt`\\$" } else { b"nrt\"\\{}" };
        c = self.current().filter(|next| !unicode && escapes.contains(next));
      }
      let raw = self.offset() == position.offset as usize;
      // A line can end with \r\n, but a loose \r is an error.
      if c == Some(b'\r') && braces == 0 && raw && self.following() != Some(b'\n') {
        c = None;
      }
      let Some(c) = c.filter(|c| *c != 0) else {
        return Err(failure("C005", "Invalid string byte or unsupported escape", Some(position)));
      };
      if raw && c == b'$' && braces == 0 && long && self.following() == Some(b'{') {
        self.advance();
        braces = 1;
      } else if raw && c == b'{' && (braces > 0 || quote == Some(b'"')) {
        braces += 1;
      } else if c == b'}' && braces > 0 {
        braces -= 1;
      }
      self.advance();
    }
    self.advance();
    Ok(())
  }

  /// A char inside an interpolated expression, such as `'"'` or `'}'`.
  fn skip_character(&mut self) {
    let text = self.source.as_bytes().get(self.offset()..).unwrap_or_default();
    let left = text.len();
    let mut end = 1;
    if left > 2 && text.get(1) == Some(&b'\\') {
      end = 3;
      while end < left && end < 12 && !matches!(text.get(end), Some(b'\'' | b'\n')) {
        end += 1;
      }
    } else if left > 2 && text.get(1) != Some(&b'\n') {
      end = 2;
      while text.get(end).is_some_and(|c| c & 0xc0 == 0x80) {
        end += 1;
      }
    }
    let count = if text.get(end) == Some(&b'\'') { end + 1 } else { 1 };
    for _ in 0..count {
      self.advance();
    }
  }
}

fn failure(code: &'static str, message: &'static str, span: Option<Span>) -> Failure {
  Failure { error: LexError { code, message }, span }
}
