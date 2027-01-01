//! Checks the programs of tests/errors, which must not compile or must stop.
//! Each one follows the comments with its errors:
//!
//! ```text
//! // error 1:9-13 C001: Unknown variable 'price'
//! // stops 1:20: Integer overflow
//! // warning 1:9-13 W001: 'price' is deprecated
//! ```
//!
//! Lines count from the program and 9-13 are the marked columns. With --update
//! the comments are written again from the current errors.
//!
//! Most programs define variables only to show something else, so W005 counts
//! in the cases that already expect one.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use peak_cli::Status;
use peak_cli::compile::{Failure, examine};
use peak_cli::console::Console;
use peak_cli::diagnostics::{Stream, print_error};
use peak_project::{Files, Project};
use peak_source::Diagnostic;

/// The longest description of what happens.
const DESCRIPTION: usize = 1023;

#[derive(Default)]
struct Totals {
  cases: u32,
  failures: u32,
}

fn is_header(line: &[u8]) -> bool {
  [&b"// error "[..], b"// stops ", b"// warning "].iter().any(|start| line.starts_with(start))
}

fn error_line(root: &str, error: &Diagnostic) -> String {
  let span = error.span;
  let mut columns = span.column.to_string();
  if span.length > 1 {
    columns.push_str(&format!("-{}", span.column + span.length - 1));
  }
  // The position of an error of another file does not belong to the program.
  let file = if error.path == root { String::new() } else { format!("{}:", error.path) };
  let kind = if error.is_warning() { "warning" } else { "error" };
  format!("// {kind} {file}{}:{columns} {}: {}", span.line, error.code, error.message)
}

/// The comments that describe what happens to the program. None if the file
/// cannot be opened.
fn describe(path: &str, text: &[u8], expected: &[u8]) -> Option<Vec<u8>> {
  // The program can import the files next to it, or itself to form a cycle.
  let mut files = Files::new(Project::new());
  let mut source = files.open_root(path).ok()?;
  source.tests = true;
  source.text = text.to_vec();
  let mut examined = examine(source, &mut files);
  if !String::from_utf8_lossy(expected).contains(" W005: ") {
    examined.warnings.retain(|warning| warning.code != "W005");
  }
  let mut result = match examined.program {
    Err(Failure::Source(errors)) => {
      let lines: Vec<String> = errors.iter().map(|error| error_line(path, error)).collect();
      return Some(lines.join("\n").into_bytes());
    }
    Err(Failure::Bytecode(error)) => format!("The bytecode is not valid: {}", error.message).into_bytes(),
    Ok(_) if !examined.warnings.is_empty() => {
      let lines: Vec<String> = examined.warnings.iter().map(|warning| error_line(path, warning)).collect();
      return Some(lines.join("\n").into_bytes());
    }
    Ok(program) => {
      let never = AtomicBool::new(false);
      match peak_vm::run(&program, &mut Console::new(&never), &never) {
        Err(stop) => {
          let position = program.program().find_position(stop.trace.offset);
          let (line, column) = position.map_or((0, 0), |found| (found.line, found.column));
          let mut result = format!("// stops {line}:{column}: ").into_bytes();
          result.extend_from_slice(&stop.message);
          result
        }
        Ok(()) => b"It ends without errors".to_vec(),
      }
    }
  };
  result.truncate(DESCRIPTION);
  Some(result)
}

/// The first line that is a header, from the start of a line.
fn next_header(text: &[u8], mut at: usize) -> usize {
  while let Some(rest) = text.get(at..).filter(|rest| !rest.is_empty() && !is_header(rest)) {
    at += rest.iter().position(|&c| c == b'\n').map_or(rest.len(), |end| end + 1);
  }
  at
}

/// Checks each case. Returns false if the file cannot be checked.
fn check_file(path: &OsString, update: bool, totals: &mut Totals) -> bool {
  let shown = path.to_string_lossy();
  let Ok(text) = fs::read(path) else {
    print_error(format_args!("{shown}: Cannot read the file"));
    return false;
  };
  let part = |start, end| text.get(start..end).unwrap_or_default();
  let mut header = next_header(&text, 0);
  let mut updated = part(0, header).to_vec();
  while header < text.len() {
    let mut start = header;
    while is_header(part(start, text.len())) {
      let rest = part(start, text.len());
      start += rest.iter().position(|&c| c == b'\n').map_or(rest.len(), |end| end + 1);
    }
    let next = next_header(&text, start);
    // The blank lines before the next case are not part of the program.
    let last = part(start, next).iter().rposition(|&c| c != b'\n');
    let mut end = last.map_or(start, |last| start + last + 1);
    if end < next {
      end += 1;
    }
    let Some(actual) = describe(&shown, part(start, end), part(header, start)) else {
      print_error(format_args!("{shown}: Cannot open input file"));
      return false;
    };
    let line = part(header, start);
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    let same = actual == line;
    totals.cases += 1;
    // A result that is not a comment cannot replace one.
    let kept = update && !same && !is_header(&actual);
    if update {
      if kept {
        updated.extend_from_slice(part(header, next));
      } else {
        updated.extend_from_slice(&actual);
        updated.push(b'\n');
        updated.extend_from_slice(part(start, next));
      }
    }
    if !same && (!update || kept) {
      totals.failures += 1;
      let number = 1 + part(0, header).iter().filter(|&&c| c == b'\n').count();
      print_error(format_args!(
        "{shown}:{number}:\n  expected: {}\n  actual:   {}",
        String::from_utf8_lossy(line),
        String::from_utf8_lossy(&actual)
      ));
    }
    header = next;
  }
  if update && fs::write(path, updated).is_err() {
    print_error(format_args!("{shown}: Cannot write the file"));
    return false;
  }
  true
}

fn run(mut arguments: Vec<OsString>) -> Status {
  let update = arguments.first().is_some_and(|first| first == "--update");
  if update {
    arguments.remove(0);
  }
  let mut totals = Totals::default();
  for path in &arguments {
    if !check_file(path, update, &mut totals) {
      totals.failures += 1;
    }
  }
  let summary = format!("{} error cases, {} failed\n", totals.cases, totals.failures);
  Stream::Output.write(summary.as_bytes());
  match totals.failures > 0 || totals.cases == 0 {
    true => Status::Failure,
    false => Status::Success,
  }
}

fn main() -> ExitCode {
  let arguments = env::args_os().skip(1).collect();
  peak_cli::on_large_stack(move || run(arguments)).into()
}
