//! The colors of a line of source.

use std::borrow::Cow;

use peak_syntax::lexer::{Lexer, Token, TokenKind};

use super::{RED, RESET};

fn style(token: &Token<'_>) -> &'static str {
  use TokenKind as K;
  match token.kind {
    K::Text | K::LongText | K::Character(_) => "\x1b[32m",
    K::Integer(_) | K::Float(_) => "\x1b[33m",
    K::Identifier if matches!(token.text, "let" | "const" | "from" | "import" | "export" | "await") => {
      "\x1b[1;35m"
    }
    K::Comment => "\x1b[2m",
    K::Plus | K::Minus | K::Star | K::Slash | K::Percent | K::Assign | K::Bang => "\x1b[36m",
    K::Ampersand | K::Pipe | K::Caret | K::Tilde | K::ShiftLeft => "\x1b[36m",
    _ => "",
  }
}

/// The bytes as text of the same length, for the lexer. The wrong ones become
/// a character that starts no token.
pub(crate) fn as_text(bytes: &[u8]) -> Cow<'_, str> {
  let Err(_) = std::str::from_utf8(bytes) else { return String::from_utf8_lossy(bytes) };
  let mut text = String::with_capacity(bytes.len());
  for chunk in bytes.utf8_chunks() {
    text.push_str(chunk.valid());
    text.extend(chunk.invalid().iter().map(|_| '\u{1}'));
  }
  Cow::Owned(text)
}

/// Appends the line with the token that starts at `mark` in red.
pub(super) fn highlight(output: &mut Vec<u8>, line: &[u8], mark: usize) {
  let text = as_text(line);
  let mut lexer = Lexer::new(&text, 0).keeping_comments();
  let mut written = 0;
  let part = |start, end| line.get(start..end).unwrap_or_default();
  while written < line.len() {
    let token = lexer.next_token();
    if token.kind == TokenKind::Eof || token.span.line != 1 {
      break;
    }
    let mut start = token.span.offset as usize;
    let mut end = start + token.span.length as usize;
    if start > line.len() || end > line.len() {
      break;
    }
    output.extend_from_slice(part(written, start));
    if token.error.is_some() {
      if start < mark && mark < line.len() {
        output.extend_from_slice(part(start, mark));
        start = mark;
      }
      if end <= start && start < line.len() {
        end = start + 1;
      }
    }
    let color = if start == mark { RED } else { style(&token) };
    output.extend_from_slice(color.as_bytes());
    output.extend_from_slice(part(start, end));
    if !color.is_empty() {
      output.extend_from_slice(RESET.as_bytes());
    }
    written = end;
    if token.error.is_some() {
      break;
    }
  }
  output.extend_from_slice(line.get(written..).unwrap_or_default());
}
