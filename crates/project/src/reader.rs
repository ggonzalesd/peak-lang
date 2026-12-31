//! Reads the part of TOML that peak.toml and peak.lock need: tables, texts and
//! lists of texts.

use peak_source::{Result, Span};

use crate::report::{error, plain};

/// A name or a text with its place in the file.
#[derive(Clone, Debug)]
pub(crate) struct Word {
  pub(crate) text: Vec<u8>,
  pub(crate) span: Span,
}

pub(crate) struct Reader<'a> {
  /// Shown in errors.
  path: &'a str,
  text: &'a [u8],
  pub(crate) at: Span,
}

fn is_control(c: u8) -> bool {
  c.is_ascii_control()
}

impl<'a> Reader<'a> {
  pub(crate) fn new(path: &'a str, text: &'a [u8]) -> Result<Self> {
    // The positions have 32 bits.
    if u32::try_from(text.len()).map_or(true, |length| length > u32::MAX - 16) {
      return Err(plain(path, "C335", "Cannot read this file"));
    }
    Ok(Self { path, text, at: Span { line: 1, column: 1, ..Span::default() } })
  }

  pub(crate) fn peek(&self) -> Option<u8> {
    self.text.get(self.at.offset as usize).copied()
  }

  pub(crate) fn advance(&mut self) {
    if self.peek() == Some(b'\n') {
      self.at.line = self.at.line.saturating_add(1);
      self.at.column = 1;
    } else {
      self.at.column = self.at.column.saturating_add(1);
    }
    self.at.offset = self.at.offset.saturating_add(1);
  }

  /// Moves past a character if it is the next one.
  pub(crate) fn skip(&mut self, c: u8) -> bool {
    let found = self.peek() == Some(c);
    if found {
      self.advance();
    }
    found
  }

  pub(crate) fn wrong<T>(&self, mut span: Span, message: &str) -> Result<T> {
    span.length = span.length.max(1);
    Err(error(self.path, span, "C335", message))
  }

  pub(crate) fn expect(&mut self, c: u8, message: &str) -> Result<()> {
    if self.skip(c) { Ok(()) } else { self.wrong(self.at, message) }
  }

  pub(crate) fn skip_spaces(&mut self) {
    while matches!(self.peek(), Some(b' ' | b'\t')) {
      self.advance();
    }
    if self.peek() == Some(b'#') {
      while self.peek().is_some_and(|c| c == b'\t' || !is_control(c)) {
        self.advance();
      }
    }
    if self.peek() == Some(b'\r') && self.text.get(self.at.offset as usize + 1) == Some(&b'\n') {
      self.advance();
    }
  }

  pub(crate) fn skip_lines(&mut self) {
    self.skip_spaces();
    while self.skip(b'\n') {
      self.skip_spaces();
    }
  }

  pub(crate) fn end_line(&mut self) -> Result<()> {
    self.skip_spaces();
    match self.peek() {
      None | Some(b'\n') => Ok(()),
      _ => self.wrong(self.at, "Expected the end of the line"),
    }
  }

  /// The length of a span that ends here.
  pub(crate) fn since(&self, start: Span) -> Span {
    Span { length: self.at.offset - start.offset, ..start }
  }

  pub(crate) fn text(&mut self) -> Result<Word> {
    let start = self.at;
    let Some(quote @ (b'"' | b'\'')) = self.peek() else {
      return self.wrong(start, "Expected a text between quotes");
    };
    self.advance();
    let mut text = Vec::new();
    while self.peek() != Some(quote) {
      let c = match self.peek() {
        Some(b'\\') if quote == b'"' => {
          let escape = self.at;
          self.advance();
          match self.peek() {
            Some(c @ (b'"' | b'\\')) => c,
            _ => return self.wrong(escape, "Only \\\" and \\\\ are valid here"),
          }
        }
        Some(c) if !is_control(c) => c,
        _ => return self.wrong(self.since(start), "This text has no closing quote"),
      };
      text.push(c);
      self.advance();
    }
    self.advance();
    Ok(Word { text, span: self.since(start) })
  }

  pub(crate) fn name(&mut self) -> Result<Word> {
    if matches!(self.peek(), Some(b'"' | b'\'')) {
      return self.text();
    }
    let start = self.at;
    while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_') {
      self.advance();
    }
    let span = self.since(start);
    if span.length == 0 {
      return self.wrong(start, "Expected a name");
    }
    let text = self.text.get(start.offset as usize..self.at.offset as usize).unwrap_or_default();
    Ok(Word { text: text.to_vec(), span })
  }
}
