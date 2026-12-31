//! The lines of the results and the summary.

use crate::diagnostics::Stream;

#[derive(Clone, Copy)]
pub(super) enum Mark {
  Passed,
  Failed,
  /// Skipped or to do.
  Skipped,
  /// A test that is known to fail.
  Known,
}

/// The start of the line of a test, without its end.
pub(super) fn line(depth: u32, mark: Mark, name: &[u8]) -> Vec<u8> {
  let (color, symbol) = match mark {
    Mark::Passed => ("\x1b[32m", "✓"),
    Mark::Failed => ("\x1b[1;31m", "✗"),
    Mark::Skipped => ("\x1b[33m", "-"),
    Mark::Known => ("\x1b[33m", "!"),
  };
  let (color, reset) = if Stream::Output.use_color() { (color, "\x1b[0m") } else { ("", "") };
  let mut text = indent(depth);
  text.extend_from_slice(std::format!("{color}{symbol}{reset} ").as_bytes());
  text.extend_from_slice(name);
  text
}

/// Two spaces for each group around a line, and two for the file.
pub(super) fn indent(depth: u32) -> Vec<u8> {
  vec![b' '; 2 * depth as usize + 2]
}

#[derive(Default)]
pub(super) struct Totals {
  pub passed: u32,
  pub failed: u32,
  pub skipped: u32,
  pub pending: u32,
  pub known: u32,
  /// Not run because of .only.
  pub ignored: u32,
  /// Files with errors.
  pub broken: u32,
}

impl Totals {
  /// The tests that have a line.
  pub fn total(&self) -> u32 {
    self.passed + self.failed + self.skipped + self.pending + self.known
  }

  pub fn summary(&self) -> String {
    let start = if self.total() > 0 { "\n" } else { "" };
    let mut text = std::format!("{start}{} passed", self.passed);
    let plural = |count, one, many| if count == 1 { one } else { many };
    let rest = [
      (self.failed, "failed"),
      (self.known, plural(self.known, "known failure", "known failures")),
      (self.skipped, "skipped"),
      (self.pending, "todo"),
      (self.ignored, "not run because of .only"),
      (self.broken, plural(self.broken, "file with errors", "files with errors")),
    ];
    for (count, words) in rest {
      if count > 0 {
        text.push_str(&std::format!(", {count} {words}"));
      }
    }
    text.push('\n');
    text
  }
}

#[cfg(test)]
mod tests {
  use super::Totals;

  #[test]
  fn summary_shows_what_happened() {
    let totals = Totals { passed: 2, known: 1, broken: 2, ..Totals::default() };
    assert_eq!(totals.summary(), "\n2 passed, 1 known failure, 2 files with errors\n");
    assert_eq!(Totals { broken: 1, ..Totals::default() }.summary(), "0 passed, 1 file with errors\n");
  }
}
