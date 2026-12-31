//! One wrong value must give one error, at its own line. Any other error would
//! be a consequence of it.

#![expect(clippy::expect_used, clippy::panic, reason = "a program that cannot be read has to stop the test")]

use std::path::{Path, PathBuf};

use peak_cli::compile::{Failure, compile};
use peak_project::{Files, Project};

fn programs(folder: &Path, found: &mut Vec<PathBuf>) {
  for entry in std::fs::read_dir(folder).expect("the folder exists") {
    let path = entry.expect("the entry exists").path();
    if path.is_dir() {
      programs(&path, found);
    } else if path.extension().is_some_and(|extension| extension == "peak") {
      found.push(path);
    }
  }
}

/// The line with a value that does not exist.
fn broken(line: &str) -> Option<String> {
  if !line.ends_with(';') || line.contains("=>") || line.contains(['`', '{']) {
    return None;
  }
  let start = line.trim_start();
  if let Some(at) = line.find(" = ").filter(|_| start.starts_with("let ") || start.starts_with("const ")) {
    return Some(format!("{} = unknown_value;", &line[..at]));
  }
  let margin = &line[..line.len() - start.len()];
  start.starts_with("return ").then(|| format!("{margin}return unknown_value;"))
}

/// The lines of the errors of the program. None if it has none.
fn errors(path: &str, text: String) -> Option<Vec<(String, u32)>> {
  let mut files = Files::new(Project::new());
  let mut source = files.open_root(path).expect("the program opens");
  source.tests = true;
  source.text = text.into_bytes();
  match compile(source, &mut files) {
    Ok(_) => None,
    Err(Failure::Source(errors)) => {
      Some(errors.into_iter().map(|error| (error.path, error.span.line)).collect())
    }
    Err(Failure::Bytecode(error)) => panic!("{path}: {}", error.message),
  }
}

fn check(folder: &str) {
  let mut found = Vec::new();
  programs(Path::new(folder), &mut found);
  found.sort();
  let mut cases = 0;
  for path in &found {
    let path = path.to_str().expect("a path in UTF-8");
    let text = std::fs::read_to_string(path).expect("the program is there");
    let lines: Vec<&str> = text.lines().collect();
    let mut wrong = lines.iter().enumerate().filter_map(|(at, line)| Some((at, broken(line)?))).peekable();
    if wrong.peek().is_none() || errors(path, text.clone()).is_some() {
      continue;
    }
    // Every line would take a minute.
    for (at, line) in wrong.step_by(5) {
      let mut changed = lines.clone();
      changed[at] = &line;
      let here = vec![(path.to_owned(), at as u32 + 1)];
      assert_eq!(errors(path, changed.join("\n")), Some(here), "{path}:{}: {line}", at + 1);
      cases += 1;
    }
  }
  assert!(cases > 20, "only {cases} cases in {folder}");
}

fn on_large_stack(folder: &'static str) {
  let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
  let work = move || check(&format!("{root}{folder}"));
  let thread = std::thread::Builder::new().stack_size(peak_syntax::STACK_SIZE).spawn(work);
  thread.expect("the thread starts").join().expect("no wrong error");
}

#[test]
fn one_error_in_the_language_tests() {
  on_large_stack("tests/language");
}

#[test]
fn one_error_in_the_examples() {
  on_large_stack("examples");
}

#[test]
fn one_error_in_the_libraries() {
  on_large_stack("libs/std");
}
