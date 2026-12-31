//! What the format changes in a text.

use crate::position::{Encoding, Lines};
use crate::protocol::{Range, TextEdit};

/// The lines that are equal at both ends stay out, so that the editor keeps the
/// cursor and the marks. None if nothing changes.
pub(crate) fn between(old: &str, new: &str, encoding: Encoding) -> Option<TextEdit> {
  if old == new {
    return None;
  }
  let same = |(a, b): &(&str, &str)| a == b;
  let start: usize = lines(old).zip(lines(new)).take_while(same).map(|(line, _)| line.len()).sum();
  let (old_rest, new_rest) = (&old[start..], &new[start..]);
  let end: usize =
    lines(old_rest).rev().zip(lines(new_rest).rev()).take_while(same).map(|(line, _)| line.len()).sum();
  let positions = Lines::new(old, encoding);
  let range = Range { start: positions.position(start), end: positions.position(old.len() - end) };
  Some(TextEdit { range, new_text: new_rest[..new_rest.len() - end].to_owned() })
}

fn lines(text: &str) -> impl DoubleEndedIterator<Item = &str> {
  text.split_inclusive('\n')
}

#[cfg(test)]
mod tests {
  use super::between;
  use crate::position::Encoding;

  #[test]
  fn only_the_lines_that_change() {
    let cases = [
      ("a\nb\nc\n", "a\nB\nc\n", [1, 0, 2, 0], "B\n"),
      ("a\nc\n", "a\nb\nc\n", [1, 0, 1, 0], "b\n"),
      ("a\na\na\n", "a\n", [1, 0, 3, 0], ""),
      ("a", "a\n", [0, 0, 0, 1], "a\n"),
      ("a\n\n", "a\n", [1, 0, 2, 0], ""),
      ("", "a\n", [0, 0, 0, 0], "a\n"),
    ];
    for (old, new, range, text) in cases {
      let edit = between(old, new, Encoding::Utf16).unwrap();
      let (start, end) = (edit.range.start, edit.range.end);
      assert_eq!([start.line, start.character, end.line, end.character], range, "{old:?}");
      assert_eq!(edit.new_text, text, "{old:?}");
    }
    assert_eq!(between("a", "a", Encoding::Utf16), None);
  }
}
