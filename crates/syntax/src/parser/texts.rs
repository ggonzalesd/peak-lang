//! Decodes the escapes of a text and parses its expressions at their place in
//! the source.

use peak_source::{Result, Span};

use super::Parser;
use crate::ast::{Expr, ExprKind, Text};
use crate::error;
use crate::lexer::{Token, TokenKind};

/// The lines of a text between backticks that starts with a line break. The
/// spaces before the closing backtick are the margin that every line loses.
struct Lines<'a> {
  /// Without the first and the last line break.
  start: usize,
  end: usize,
  margin: Option<&'a [u8]>,
}

fn is_space(byte: Option<&u8>) -> bool {
  matches!(byte, Some(b' ' | b'\t' | b'\r'))
}

fn text_lines<'a>(token: &Token<'a>) -> Result<Lines<'a>> {
  let text = token.text.as_bytes();
  let plain = Lines { start: 0, end: text.len(), margin: None };
  let first = text.iter().take_while(|c| is_space(Some(c))).count();
  if token.kind != TokenKind::LongText || text.get(first) != Some(&b'\n') {
    return Ok(plain);
  }
  let last = text.iter().rposition(|c| *c == b'\n').map_or(0, |at| at + 1);
  let margin = text.get(last..).unwrap_or_default();
  if !margin.iter().all(|c| is_space(Some(c))) {
    let breaks = text.iter().filter(|c| **c == b'\n').count() as u32;
    let closing = Span {
      offset: token.span.offset + text.len() as u32 + 1,
      line: token.span.line + breaks,
      column: margin.len() as u32 + 1,
      length: 1,
      file: token.span.file,
    };
    let message = "The closing ` goes on its own line. The spaces before it are the margin of the text";
    return Err(error(closing, "C105", message));
  }
  let start = first + 1;
  let mut end = last.saturating_sub(1);
  if end > start && text.get(end - 1) == Some(&b'\r') {
    end -= 1;
  }
  Ok(Lines { start, end: end.max(start), margin: Some(margin) })
}

/// The position after the margin of the line that starts at `at`.
fn skip_margin(text: &[u8], lines: &Lines, margin: &[u8], at: usize, position: Span) -> Result<usize> {
  let mut blank = at;
  while blank < lines.end && is_space(text.get(blank)) {
    blank += 1;
  }
  if lines.end.saturating_sub(at) >= margin.len() && text.get(at..at + margin.len()) == Some(margin) {
    return Ok(at + margin.len());
  }
  if blank == lines.end || text.get(blank) == Some(&b'\n') {
    return Ok(blank);
  }
  let by = (blank - at) as u32;
  let span = Span { column: position.column + by, offset: position.offset + by, length: 1, ..position };
  Err(error(span, "C105", "This line needs at least the margin of the closing `"))
}

fn moved(span: Span, by: usize) -> Span {
  Span { offset: span.offset + by as u32, column: span.column + by as u32, ..span }
}

/// Where the reading of a text is.
struct Cursor {
  /// The place in the source of the byte of the text at `from`.
  place: Span,
  from: usize,
  /// The next byte of the text.
  at: usize,
}

impl Parser<'_> {
  pub(super) fn string_literal(&mut self) -> Result<Expr> {
    let token = self.current;
    let text = token.text.as_bytes();
    let lines = text_lines(&token)?;
    let mut result = self.node(ExprKind::Boolean(false));
    let mut parts = Vec::new();
    let mut value = Vec::new();
    let place = moved(token.span, 1);
    let mut cursor = Cursor { place, from: 0, at: 0 };
    if let Some(margin) = lines.margin {
      cursor.place.offset += lines.start as u32;
      cursor.place.line += 1;
      cursor.place.column = 1;
      cursor.from = skip_margin(text, &lines, margin, lines.start, cursor.place)?;
      cursor.place = moved(cursor.place, cursor.from - lines.start);
      cursor.at = cursor.from;
    }
    let long = token.kind == TokenKind::LongText;
    while cursor.at < lines.end {
      let at = cursor.at;
      let Some(&c) = text.get(at) else { break };
      cursor.at += 1;
      let next = text.get(at + 1).copied();
      match c {
        b'\\' => cursor.at = self.escape(&token, at + 1, &mut value)?,
        b'\r' if long && next == Some(b'\n') => {}
        b'\n' => {
          value.push(c);
          self.next_line(&token, &lines, &mut cursor)?;
        }
        _ if if long { c != b'$' || next != Some(b'{') } else { c != b'{' } => value.push(c),
        _ => {
          if !value.is_empty() {
            parts.push(self.text_part(&token, std::mem::take(&mut value))?);
          }
          let open = if long { at + 1 } else { at };
          let code = moved(cursor.place, open + 1 - cursor.from);
          parts.push(self.interpolated(&token, code, &mut cursor)?);
        }
      }
    }
    if parts.is_empty() {
      result.kind = ExprKind::Text(self.decoded(&token, value)?);
    } else {
      if !value.is_empty() {
        parts.push(self.text_part(&token, value)?);
      }
      result.kind = ExprKind::Interpolation(parts);
    }
    self.advance()?;
    Ok(result)
  }

  fn next_line(&mut self, token: &Token, lines: &Lines, cursor: &mut Cursor) -> Result<()> {
    cursor.place.offset += (cursor.at - cursor.from) as u32;
    cursor.place.line += 1;
    cursor.place.column = 1;
    cursor.from = cursor.at;
    if let Some(margin) = lines.margin {
      let next = skip_margin(token.text.as_bytes(), lines, margin, cursor.from, cursor.place)?;
      cursor.place = moved(cursor.place, next - cursor.from);
      cursor.from = next;
      cursor.at = next;
    }
    Ok(())
  }

  /// Decodes the escape whose name is at `at`. Returns the byte after it. The
  /// lexer already checked it.
  fn escape(&self, token: &Token, at: usize, value: &mut Vec<u8>) -> Result<usize> {
    let wrong = || error(token.span, "C005", "Invalid string byte or unsupported escape");
    let name = *token.text.as_bytes().get(at).ok_or_else(wrong)?;
    if name != b'u' {
      value.push(match name {
        b'n' => b'\n',
        b'r' => b'\r',
        b't' => b'\t',
        other => other,
      });
      return Ok(at + 1);
    }
    let rest = token.text.get(at + 2..).ok_or_else(wrong)?;
    let (digits, _) = rest.split_once('}').ok_or_else(wrong)?;
    let point = u32::from_str_radix(digits, 16).map_err(|_| wrong())?;
    let character = char::from_u32(point).ok_or_else(wrong)?;
    value.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
    Ok(at + 3 + digits.len())
  }

  fn decoded(&self, token: &Token, value: Vec<u8>) -> Result<Text> {
    match String::from_utf8(value) {
      Ok(value) => Ok(Text::from(value)),
      Err(_) => Err(error(token.span, "C111", "The source is not valid UTF-8")),
    }
  }

  fn text_part(&self, token: &Token, value: Vec<u8>) -> Result<Expr> {
    let mut part = self.node(ExprKind::Text(self.decoded(token, value)?));
    part.start = token.span;
    part.mark = token.span;
    part.after = token.span;
    part.end = token.span.offset + token.span.length;
    Ok(part)
  }

  /// Parses the expression that starts at `code` and leaves the cursor at its
  /// closing brace.
  fn interpolated(&mut self, token: &Token, code: Span, cursor: &mut Cursor) -> Result<Expr> {
    let saved = (self.lexer, self.current, self.lookahead, self.after_dot);
    let outer = (self.braces, self.groups, self.last_line, self.embedded);
    self.lexer.seek(code);
    self.lookahead = None;
    self.after_dot = false;
    self.embedded = true;
    let value = self.embedded_expression(token, cursor);
    (self.lexer, self.current, self.lookahead, self.after_dot) = saved;
    (self.braces, self.groups, self.last_line, self.embedded) = outer;
    value
  }

  fn embedded_expression(&mut self, token: &Token, cursor: &mut Cursor) -> Result<Expr> {
    self.advance()?;
    let value = self.expression(0)?;
    let end = token.span.offset as usize + token.text.len();
    if !self.at(TokenKind::CloseBrace) || self.current.span.offset as usize > end {
      return Err(self.missing("C100", "Expected '}'"));
    }
    cursor.place = self.current.span;
    cursor.from = (self.current.span.offset - token.span.offset).saturating_sub(1) as usize;
    cursor.at = cursor.from + 1;
    Ok(value)
  }
}
