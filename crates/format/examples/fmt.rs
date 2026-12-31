//! `fmt <file>`: prints the formatted file or its first syntax error. It exists
//! to compare with `peak fmt`.

use std::path::Path;
use std::process::ExitCode;

use peak_source::{Loader, OpenError, Source};

struct Files;

fn read(path: &str) -> Result<Source, OpenError> {
  let real = std::fs::canonicalize(path).map_err(|_| OpenError::Missing)?;
  let text = std::fs::read(path).map_err(|_| OpenError::Unreadable)?;
  Ok(Source { path: path.to_owned(), identity: real.to_string_lossy().into_owned(), text, tests: false })
}

impl Loader for Files {
  fn open(&mut self, importer: &str, path: &str) -> Result<Source, OpenError> {
    if !path.starts_with("./") && !path.starts_with("../") {
      return Err(OpenError::Missing);
    }
    let folder = importer.rfind('/').and_then(|at| importer.get(..=at)).unwrap_or_default();
    let mut path = path;
    while let Some(rest) = path.strip_prefix("./") {
      path = rest;
    }
    read(&format!("{folder}{path}"))
  }
}

macro_rules! modules {
  ($($name:literal),*) => {
    fn std_source(name: &str) -> Option<&'static str> {
      match name.strip_prefix("std/")? {
        $($name => Some(include_str!(concat!("../../../libs/std/", $name, "/index.peak"))),)*
        _ => None,
      }
    }
  };
}

modules!("collections", "csv", "data", "encoding", "json", "log", "math", "prelude", "random", "toml", "url");

fn main() -> ExitCode {
  let thread = std::thread::Builder::new().stack_size(peak_syntax::STACK_SIZE);
  match thread.spawn(run).map(std::thread::JoinHandle::join) {
    Ok(Ok(status)) => status,
    _ => ExitCode::FAILURE,
  }
}

fn run() -> ExitCode {
  let Some(path) = std::env::args().nth(1) else {
    eprintln!("Usage: fmt <file>");
    return ExitCode::from(2);
  };
  if !Path::new(&path).is_file() {
    eprintln!("{path}: I/O: Cannot open source file");
    return ExitCode::FAILURE;
  }
  let Ok(root) = read(&path) else {
    eprintln!("{path}: I/O: Cannot read source file");
    return ExitCode::FAILURE;
  };
  let text = root.text.clone();
  if let Err(problem) = peak_syntax::check_syntax(root, &mut Files, std_source) {
    let span = problem.span;
    eprintln!(
      "{}:{}:{}+{} {} {}",
      problem.path, span.line, span.column, span.length, problem.code, problem.message
    );
    return ExitCode::FAILURE;
  }
  // The check found that the text is valid UTF-8.
  match peak_format::format_script(&String::from_utf8_lossy(&text)) {
    Ok(formatted) => print!("{formatted}"),
    Err(message) => {
      eprintln!("{path}: fmt: {message}");
      return ExitCode::FAILURE;
    }
  }
  ExitCode::SUCCESS
}
