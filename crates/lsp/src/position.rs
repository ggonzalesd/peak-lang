//! From the bytes of the compiler to the characters of the editor.

use peak_source::Span;

use crate::protocol::{Position, Range};

/// How the editor counts the characters of a line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Encoding {
  Utf8,
  /// The only one that every editor knows.
  #[default]
  Utf16,
}

impl Encoding {
  pub(crate) fn name(self) -> &'static str {
    match self {
      Self::Utf8 => "utf-8",
      Self::Utf16 => "utf-16",
    }
  }

  pub(crate) fn length(self, text: &str) -> u32 {
    let length = match self {
      Self::Utf8 => text.len(),
      Self::Utf16 => text.encode_utf16().count(),
    };
    u32::try_from(length).unwrap_or(u32::MAX)
  }
}

/// The start of each line of a text.
pub(crate) struct Lines<'t> {
  text: &'t str,
  starts: Vec<usize>,
  encoding: Encoding,
}

impl<'t> Lines<'t> {
  pub(crate) fn new(text: &'t str, encoding: Encoding) -> Self {
    let after_breaks = text.bytes().enumerate().filter(|(_, c)| *c == b'\n').map(|(at, _)| at + 1);
    let starts = std::iter::once(0).chain(after_breaks).collect();
    Self { text, starts, encoding }
  }

  /// An offset inside a character counts as its start, and one after the text
  /// as its end.
  pub(crate) fn position(&self, offset: usize) -> Position {
    let offset = self.text.floor_char_boundary(offset);
    let line = self.starts.partition_point(|start| *start <= offset).saturating_sub(1);
    let start = self.starts.get(line).copied().unwrap_or_default();
    let before = self.text.get(start..offset).unwrap_or_default();
    Position { line: line as u32, character: self.encoding.length(before) }
  }

  /// The byte of a position. One after the end of a line counts as its end.
  pub(crate) fn offset(&self, position: Position) -> usize {
    let Some(&start) = self.starts.get(position.line as usize) else { return self.text.len() };
    let line = self.text.get(start..).and_then(|rest| rest.lines().next()).unwrap_or_default();
    let mut left = position.character;
    for (at, character) in line.char_indices() {
      let length = self.encoding.length(character.encode_utf8(&mut [0; 4]));
      if left < length {
        return start + at;
      }
      left -= length;
    }
    start + line.len()
  }

  pub(crate) fn length(&self, text: &str) -> u32 {
    self.encoding.length(text)
  }

  /// The place of an error, or the start of the file if it has none.
  pub(crate) fn range(&self, span: Span) -> Range {
    if span.line == 0 {
      let start = Position { line: 0, character: 0 };
      return Range { start, end: start };
    }
    let start = self.starts.get(span.line as usize - 1).copied().unwrap_or(self.text.len());
    let offset = start + (span.column as usize).saturating_sub(1);
    let end = offset + span.length as usize;
    Range { start: self.position(offset), end: self.position(end) }
  }
}

#[cfg(test)]
mod tests {
  use peak_source::Span;

  use super::{Encoding, Lines};
  use crate::protocol::Position;

  fn range(text: &str, encoding: Encoding, line: u32, column: u32, length: u32) -> [u32; 4] {
    let span = Span { line, column, length, ..Span::default() };
    let range = Lines::new(text, encoding).range(span);
    [range.start.line, range.start.character, range.end.line, range.end.character]
  }

  #[test]
  fn units() {
    // The first letter has 2 bytes and the drawing 4, or 2 units of UTF-16.
    let text = "a\nñ😀bc\n";
    assert_eq!(range(text, Encoding::Utf8, 2, 7, 2), [1, 6, 1, 8]);
    assert_eq!(range(text, Encoding::Utf16, 2, 7, 2), [1, 3, 1, 5]);
  }

  #[test]
  fn offsets() {
    let text = "a\nñ😀b\r\nc";
    for encoding in [Encoding::Utf8, Encoding::Utf16] {
      let lines = Lines::new(text, encoding);
      for (offset, _) in text.char_indices().filter(|(_, c)| *c != '\n') {
        assert_eq!(lines.offset(lines.position(offset)), offset);
      }
      assert_eq!(lines.offset(Position { line: 1, character: 99 }), 9);
      assert_eq!(lines.offset(Position { line: 9, character: 0 }), text.len());
    }
  }

  #[test]
  fn edges() {
    assert_eq!(range("ab\ncd", Encoding::Utf16, 0, 0, 0), [0, 0, 0, 0]);
    assert_eq!(range("ab\ncd", Encoding::Utf16, 1, 2, 3), [0, 1, 1, 1]);
    assert_eq!(range("ab\ncd", Encoding::Utf16, 2, 3, 1), [1, 2, 1, 2]);
    assert_eq!(range("ab\ncd", Encoding::Utf16, 9, 1, 1), [1, 2, 1, 2]);
    assert_eq!(range("", Encoding::Utf16, 1, 1, 1), [0, 0, 0, 0]);
  }
}
