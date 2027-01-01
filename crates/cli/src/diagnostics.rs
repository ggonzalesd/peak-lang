//! Errors for the user, with the line of the source.

pub(crate) mod highlight;

use std::borrow::Cow;
use std::env;
use std::ffi::OsStr;
use std::fmt;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Cursor, IsTerminal, Seek, SeekFrom, Write};
use std::sync::OnceLock;

use peak_bytecode::program::Program;
use peak_source::{Diagnostic, Span};
use peak_vm::{MAX_TRACE, Trace};

const RED: &str = "\x1b[1;31m";
const YELLOW: &str = "\x1b[1;33m";
const RESET: &str = "\x1b[0m";
/// The longest path of a position, in bytes.
const LONGEST_PATH: usize = 4095;
/// Bytes of a line of source that an error shows.
pub const LONGEST_LINE: usize = 200;
/// Bytes that it shows before the error if the line is longer.
const BEFORE_ERROR: usize = 60;
const CUT: &[u8] = b"...";

/// Where the errors go. `peak test` puts them with the results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
  Output,
  Errors,
}

impl Stream {
  /// What cannot be written is lost.
  pub fn write(self, bytes: &[u8]) {
    let _ = match self {
      Self::Output => io::stdout().write_all(bytes),
      Self::Errors => io::stderr().write_all(bytes),
    };
  }

  pub fn use_color(self) -> bool {
    let set = |name| env::var_os(name).filter(|value| !value.is_empty());
    if set("NO_COLOR").is_some() {
      return false;
    }
    if set("CLICOLOR_FORCE").is_some_and(|value| value != "0") {
      return true;
    }
    let terminal = match self {
      Self::Output => io::stdout().is_terminal(),
      Self::Errors => io::stderr().is_terminal(),
    };
    terminal && env::var_os("TERM").is_some_and(|term| term != OsStr::new("dumb"))
  }
}

trait Lines: BufRead + Seek {}

impl<T: BufRead + Seek> Lines for T {}

/// The name and the text of the code that has no file. A process has one.
static CODE: OnceLock<(String, Vec<u8>)> = OnceLock::new();

/// Its errors also show the line.
pub fn remember_code(name: &str, text: &[u8]) {
  CODE.get_or_init(|| (name.to_owned(), text.to_vec()));
}

fn open_source(path: &str) -> Option<Box<dyn Lines>> {
  match CODE.get() {
    Some((name, text)) if name == path => Some(Box::new(Cursor::new(text))),
    _ => Some(Box::new(BufReader::new(File::open(path).ok()?))),
  }
}

pub fn print_error(line: fmt::Arguments<'_>) {
  Stream::Errors.write(std::format!("{line}\n").as_bytes());
}

/// More errors than these do not fit in a screen.
pub const MOST_ERRORS: usize = 20;

pub fn report_all(stream: Stream, errors: &[Diagnostic]) {
  report_some(stream, errors, MOST_ERRORS);
}

pub fn report_some(stream: Stream, errors: &[Diagnostic], most: usize) {
  for error in errors.iter().take(most) {
    report_compile(stream, error);
  }
  let count = errors.len();
  if count > most {
    stream.write(std::format!("... and {} more\n", count - most).as_bytes());
  }
  if count > 1 {
    let kind = if errors.iter().all(Diagnostic::is_warning) { "warnings" } else { "errors" };
    stream.write(std::format!("{count} {kind}\n").as_bytes());
  }
}

pub fn report_compile(stream: Stream, error: &Diagnostic) {
  let color = stream.use_color();
  let span = error.span;
  let mut text = error.path.clone().into_bytes();
  if span.line > 0 {
    text.extend_from_slice(std::format!(":{}:{}", span.line, span.column).as_bytes());
  }
  let (kind, paint) = if error.is_warning() { ("warning", YELLOW) } else { ("error", RED) };
  let (start, end) = if color { (paint, RESET) } else { ("", "") };
  let header = std::format!(": {start}{kind}[{}]{end}: {}\n", error.code, error.message);
  text.extend_from_slice(header.as_bytes());
  if span.line > 0
    && let Some(mut source) = open_source(&error.path)
  {
    let start = u64::from(span.offset.saturating_sub(span.column.saturating_sub(1)));
    if source.seek(SeekFrom::Start(start)).is_ok() {
      excerpt(&mut text, &mut source, span, color);
    }
  }
  stream.write(&text);
}

pub struct Runtime<'a> {
  /// The file that was run.
  pub path: &'a str,
  pub program: &'a Program,
  pub trace: &'a Trace,
  pub message: &'a [u8],
  /// The line is only shown if the program was just compiled from the source.
  pub from_source: bool,
}

pub fn report_runtime(stream: Stream, error: &Runtime<'_>) {
  let color = stream.use_color();
  let (start, end) = if color { (RED, RESET) } else { ("", "") };
  let Runtime { path, program, trace, message, from_source } = *error;
  let mut text = Vec::new();
  let Some(position) = program.find_position(trace.offset) else {
    let header = std::format!("{path}: {start}runtime error{end} (byte {}): ", trace.offset);
    text.extend_from_slice(header.as_bytes());
    text.extend_from_slice(message);
    text.push(b'\n');
    return stream.write(&text);
  };
  let file = position.path.get(..LONGEST_PATH).unwrap_or(position.path);
  let kind = if trace.detail.is_some() { "assert failed" } else { "runtime error" };
  text.extend_from_slice(file);
  let header = std::format!(":{}:{}: {start}{kind}{end}", position.line, position.column);
  text.extend_from_slice(header.as_bytes());
  if !message.is_empty() {
    text.extend_from_slice(b": ");
    text.extend_from_slice(message);
  }
  text.push(b'\n');
  if from_source && let Some(mut source) = open_at_line(file, position.line) {
    let span = Span { line: position.line, column: position.column, length: 1, ..Span::default() };
    excerpt(&mut text, &mut source, span, color);
  }
  if let Some(detail) = trace.detail.as_deref().filter(|detail| !detail.is_empty()) {
    text.extend_from_slice(detail);
    text.push(b'\n');
  }
  calls(&mut text, program, trace);
  stream.write(&text);
}

fn calls(text: &mut Vec<u8>, program: &Program, trace: &Trace) {
  for &call in trace.calls.iter().take(trace.call_count.min(MAX_TRACE)) {
    if let Some(position) = program.find_position(call) {
      text.extend_from_slice(b"  called from ");
      text.extend_from_slice(position.path);
      text.extend_from_slice(std::format!(":{}:{}\n", position.line, position.column).as_bytes());
    }
  }
  if trace.call_count > MAX_TRACE {
    let more = std::format!("  and {} more calls\n", trace.call_count - MAX_TRACE);
    text.extend_from_slice(more.as_bytes());
  }
}

/// The file from the start of a line, if it has that many.
fn open_at_line(path: &[u8], line: u32) -> Option<Box<dyn Lines>> {
  let path = std::str::from_utf8(path).ok()?;
  let mut source = open_source(path)?;
  let mut skipped = Vec::new();
  for _ in 1..line {
    skipped.clear();
    source.read_until(b'\n', &mut skipped).ok()?;
    if skipped.last() != Some(&b'\n') {
      return None;
    }
  }
  Some(source)
}

/// The next line of the source with a mark under the span.
fn excerpt(text: &mut Vec<u8>, source: &mut impl BufRead, span: Span, color: bool) {
  let mut line = Vec::new();
  if source.read_until(b'\n', &mut line).is_err() {
    return;
  }
  let length = line.iter().position(|c| matches!(c, b'\r' | b'\n' | 0)).unwrap_or(line.len());
  line.truncate(length);
  let column = (span.column.saturating_sub(1) as usize).min(line.len());
  let marks = (span.length.max(1) as usize).min((line.len() - column).max(1));
  let (shown, column, marks) = visible(&line, column, marks);
  let number = std::format!("{} | ", span.line);
  text.extend_from_slice(number.as_bytes());
  if color && shown.len() == line.len() {
    highlight::highlight(text, &shown, column);
  } else {
    text.extend_from_slice(&shown);
  }
  text.push(b'\n');
  text.resize(text.len() + number.len() - 3, b' ');
  text.extend_from_slice(b" | ");
  text.extend(shown.iter().take(column).map(|&c| if c == b'\t' { b'\t' } else { b' ' }));
  if color {
    text.extend_from_slice(RED.as_bytes());
  }
  text.push(b'^');
  text.resize(text.len() + marks - 1, b'~');
  if color {
    text.extend_from_slice(RESET.as_bytes());
  }
  text.push(b'\n');
}

/// The part of a long line around the error, with its column and marks there.
/// A generated file can have megabytes in one line.
fn visible(line: &[u8], column: usize, marks: usize) -> (Cow<'_, [u8]>, usize, usize) {
  if line.len() <= LONGEST_LINE {
    return (Cow::Borrowed(line), column, marks);
  }
  // Not in the middle of a character.
  let whole = |mut at: usize| {
    while line.get(at).is_some_and(|byte| byte & 0xc0 == 0x80) {
      at -= 1;
    }
    at
  };
  let start = whole(column.saturating_sub(BEFORE_ERROR));
  let end = whole((start + LONGEST_LINE).min(line.len()));
  let mut shown = Vec::new();
  if start > 0 {
    shown.extend_from_slice(CUT);
  }
  let column = shown.len() + column - start;
  shown.extend_from_slice(line.get(start..end).unwrap_or_default());
  let marks = marks.min(shown.len().saturating_sub(column).max(1));
  if end < line.len() {
    shown.extend_from_slice(CUT);
  }
  (Cow::Owned(shown), column, marks)
}

#[cfg(test)]
mod tests {
  use super::{LONGEST_LINE, visible};

  #[test]
  fn long_lines() {
    let (shown, column, marks) = visible(b"let x = 1;", 4, 1);
    assert_eq!((&*shown, column, marks), (&b"let x = 1;"[..], 4, 1));

    let line = "9".repeat(3_000_000);
    let (shown, column, marks) = visible(line.as_bytes(), 0, line.len());
    assert_eq!((shown.len(), column, marks), (LONGEST_LINE + 3, 0, LONGEST_LINE));

    let line = format!("{}!{}", "ñ".repeat(1000), "ñ".repeat(1000));
    let (shown, column, marks) = visible(line.as_bytes(), 2000, 1);
    assert_eq!((shown.get(column), marks), (Some(&b'!'), 1));
    assert!(std::str::from_utf8(&shown).is_ok_and(|text| text.starts_with("...") && text.ends_with("...")));

    let line = "a".repeat(1000);
    let (shown, column, marks) = visible(line.as_bytes(), 1000, 1);
    assert_eq!((shown.len(), column, marks), (column, 63, 1));
  }
}
