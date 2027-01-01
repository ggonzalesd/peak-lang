//! What a command finds in the files, as text or as JSON.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};

use peak_project::identity;
use peak_source::{Diagnostic, Span};
use serde::Serialize;

use super::print_error;
use crate::Status;
use crate::diagnostics::{LONGEST_LINE, MOST_ERRORS, Stream, report_some};

/// How `peak check` shows what it finds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
  pub json: bool,
  /// Without it, a screen of them as text and all of them as JSON.
  pub max_errors: Option<usize>,
  pub deny_warnings: bool,
}

/// One that is not in the code, such as a file that cannot be opened.
struct Other {
  path: String,
  phase: &'static str,
  message: String,
}

#[derive(Default)]
pub struct Problems {
  others: Vec<Other>,
  errors: Vec<Diagnostic>,
  warnings: Vec<Diagnostic>,
}

/// Each problem once. Many files can import a wrong one.
fn add(known: &mut Vec<Diagnostic>, found: Vec<Diagnostic>) {
  for problem in found {
    // The number of a file depends on which one was opened first.
    let same = |known: &Diagnostic| {
      (known.span.line, known.span.column, known.code)
        == (problem.span.line, problem.span.column, problem.code)
        && (known.path == problem.path || identity(&known.path) == identity(&problem.path))
        && known.message == problem.message
    };
    if !known.iter().any(same) {
      known.push(problem);
    }
  }
}

impl Problems {
  pub fn other(&mut self, path: &str, phase: &'static str, message: impl Into<String>) {
    self.others.push(Other { path: path.to_owned(), phase, message: message.into() });
  }

  pub fn errors(&mut self, found: Vec<Diagnostic>) {
    add(&mut self.errors, found);
  }

  pub fn warnings(&mut self, found: Vec<Diagnostic>) {
    add(&mut self.warnings, found);
  }

  pub fn show(&self, shown: Shown) -> Status {
    if shown.json {
      let Ok(mut text) = self.to_json(shown.max_errors) else {
        print_error(format_args!("peak: The errors cannot be written as JSON"));
        return Status::Failure;
      };
      text.push('\n');
      Stream::Output.write(text.as_bytes());
    } else {
      for Other { path, phase, message } in &self.others {
        print_error(format_args!("{path}: {phase}: {message}"));
      }
      // The errors go last, where they are seen.
      report_some(Stream::Errors, &self.warnings, MOST_ERRORS);
      report_some(Stream::Errors, &self.errors, shown.max_errors.unwrap_or(MOST_ERRORS));
    }
    let wrong = !self.others.is_empty() || !self.errors.is_empty();
    if wrong || (shown.deny_warnings && !self.warnings.is_empty()) {
      Status::Failure
    } else {
      Status::Success
    }
  }

  fn to_json(&self, max_errors: Option<usize>) -> serde_json::Result<String> {
    let others = self.others.iter().map(Problem::other);
    let errors = others.chain(self.errors.iter().map(|error| Problem::located(error, "error")));
    let warnings = self.warnings.iter().map(|warning| Problem::located(warning, "warning"));
    serde_json::to_string_pretty(&Document {
      errors: self.others.len() + self.errors.len(),
      warnings: self.warnings.len(),
      problems: errors.take(max_errors.unwrap_or(usize::MAX)).chain(warnings).collect(),
    })
  }
}

/// The counts are the ones of all the problems, also with `--max-errors`.
#[derive(Serialize)]
struct Document<'a> {
  errors: usize,
  warnings: usize,
  problems: Vec<Problem<'a>>,
}

#[derive(Serialize)]
struct Problem<'a> {
  severity: &'static str,
  code: &'static str,
  message: &'a str,
  path: &'a str,
  #[serde(flatten)]
  place: Option<Place>,
}

#[derive(Serialize)]
struct Place {
  line: u32,
  column: u32,
  length: u32,
  source: Option<String>,
}

impl<'a> Problem<'a> {
  fn other(Other { path, phase, message }: &'a Other) -> Self {
    Self { severity: "error", code: phase, message, path, place: None }
  }

  fn located(problem: &'a Diagnostic, severity: &'static str) -> Self {
    let Diagnostic { code, message, path, span } = problem;
    let Span { line, column, length, .. } = *span;
    let place = (line > 0).then(|| Place { line, column, length, source: source_line(path, *span) });
    Self { severity, code, message, path, place }
  }
}

/// The start of the line, if the file can be read. A generated file can have megabytes in one.
fn source_line(path: &str, span: Span) -> Option<String> {
  let mut file = File::open(path).ok()?;
  let start = span.offset.saturating_sub(span.column.saturating_sub(1));
  file.seek(SeekFrom::Start(u64::from(start))).ok()?;
  let most = LONGEST_LINE.max(span.column as usize + LONGEST_LINE / 2).min(10 * LONGEST_LINE);
  let mut bytes = Vec::new();
  BufReader::new(file).take(most as u64).read_to_end(&mut bytes).ok()?;
  let line = bytes.split(|byte| matches!(byte, b'\n' | b'\r')).next()?;
  Some(String::from_utf8_lossy(line).into_owned())
}
