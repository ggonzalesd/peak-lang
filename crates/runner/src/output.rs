//! The output of the process, and the error that stops a program.

use std::env;
use std::ffi::OsStr;
use std::fmt;
use std::io::{self, IsTerminal, Write};

use peak_bytecode::program::Program;
use peak_vm::{MAX_TRACE, Trace};

pub const RED: &str = "\x1b[1;31m";
pub const RESET: &str = "\x1b[0m";
/// The longest path of a position, in bytes.
const LONGEST_PATH: usize = 4095;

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

pub fn print_error(line: fmt::Arguments<'_>) {
  Stream::Errors.write(std::format!("{line}\n").as_bytes());
}

pub struct Runtime<'a> {
  /// The file that was run.
  pub path: &'a str,
  pub program: &'a Program,
  pub trace: &'a Trace,
  pub message: &'a [u8],
}

/// The text of an error that stopped a program. `excerpt` adds the line of a
/// file, if its source is here.
pub fn runtime_error(
  error: &Runtime<'_>,
  color: bool,
  excerpt: impl FnOnce(&mut Vec<u8>, &[u8], (u32, u32)),
) -> Vec<u8> {
  let (start, end) = if color { (RED, RESET) } else { ("", "") };
  let Runtime { path, program, trace, message } = *error;
  let mut text = Vec::new();
  let Some(position) = program.find_position(trace.offset) else {
    let header = std::format!("{path}: {start}runtime error{end} (byte {}): ", trace.offset);
    text.extend_from_slice(header.as_bytes());
    text.extend_from_slice(message);
    text.push(b'\n');
    return text;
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
  excerpt(&mut text, file, (position.line, position.column));
  if let Some(detail) = trace.detail.as_deref().filter(|detail| !detail.is_empty()) {
    text.extend_from_slice(detail);
    text.push(b'\n');
  }
  calls(&mut text, program, trace);
  text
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
