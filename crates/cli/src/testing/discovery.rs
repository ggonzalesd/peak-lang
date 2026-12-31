//! The files with tests, compiled.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::Path;

use peak_bytecode::program::TestKind;
use peak_bytecode::verify::Verified;
use peak_project::{Files, Project};
use peak_syntax::lexer::{Lexer, TokenKind};

use crate::compile::{self, Failure, RootError};
use crate::diagnostics::highlight::as_text;
use crate::diagnostics::{Stream, print_error, report_all};

/// A file with tests.
pub(super) struct Suite {
  pub path: String,
  pub program: Verified,
}

pub(super) struct Discovery {
  files: Files,
  pub suites: Vec<Suite>,
  /// Some test has .only, so the others do not run.
  pub only: bool,
  /// Files and folders with errors.
  pub broken: u32,
}

impl Discovery {
  pub fn new() -> Self {
    Self { files: Files::new(Project::new()), suites: Vec::new(), only: false, broken: 0 }
  }

  /// A folder gives the files with tests inside it. A file that the user wrote
  /// is compiled even if it has none.
  pub fn add(&mut self, path: &OsStr, explicit: bool) {
    let found = Path::new(path);
    let info = if explicit { fs::metadata(found) } else { fs::symlink_metadata(found) };
    // The C does not open an empty path.
    let Some(info) = info.ok().filter(|_| !path.is_empty()) else {
      return self.fail(path, "Cannot open input file");
    };
    if info.is_dir() {
      return self.add_folder(path);
    }
    let wanted =
      explicit || (info.is_file() && path.as_encoded_bytes().ends_with(b".peak") && may_have_tests(found));
    if wanted {
      self.add_file(path);
    }
  }

  fn fail(&mut self, path: &OsStr, message: &str) {
    print_error(format_args!("{}: I/O: {message}", path.to_string_lossy()));
    self.broken += 1;
  }

  fn add_folder(&mut self, path: &OsStr) {
    let Some(names) = names(Path::new(path)) else {
      return self.fail(path, "Cannot read folder");
    };
    let folder = path.as_encoded_bytes();
    for name in names {
      let mut child = OsString::new();
      if folder != b"." {
        child.push(path);
        if !folder.ends_with(b"/") {
          child.push("/");
        }
      }
      child.push(name);
      self.add(&child, false);
    }
  }

  fn add_file(&mut self, path: &OsStr) {
    let opened = match path.to_str() {
      Some(path) => self.files.open_root(path).map_err(RootError::from),
      None => Err(RootError::Missing),
    };
    let shown = path.to_string_lossy();
    let failure = match opened {
      Ok(mut source) => {
        source.tests = true;
        match compile::compile(source, &mut self.files) {
          Ok(program) => return self.keep(shown.into_owned(), program),
          Err(failure) => failure,
        }
      }
      Err(RootError::Missing) => return self.fail(path, "Cannot open input file"),
      Err(RootError::Unreadable) => Failure::Source(vec![*compile::read_error(&shown)]),
      Err(RootError::Explained(error)) => Failure::Source(vec![*error]),
    };
    match failure {
      Failure::Source(errors) => report_all(Stream::Output, &errors),
      Failure::Bytecode(error) => {
        print_error(format_args!("{shown}: verify (byte {}): {}", error.offset, error.message));
      }
    }
    self.broken += 1;
  }

  fn keep(&mut self, path: String, program: Verified) {
    let tests = &program.program().tests;
    if tests.is_empty() {
      return;
    }
    self.only |= tests.iter().any(|test| test.kind == TestKind::Only);
    self.suites.push(Suite { path, program });
  }
}

/// The entries of a folder in the order of their bytes, without the hidden ones
/// and the copies of packages.
fn names(folder: &Path) -> Option<Vec<OsString>> {
  let mut names = Vec::new();
  for entry in fs::read_dir(folder).ok()? {
    let name = entry.ok()?.file_name();
    if !name.as_encoded_bytes().starts_with(b".") && name != "vendor" {
      names.push(name);
    }
  }
  names.sort_by(|a, b| a.as_encoded_bytes().cmp(b.as_encoded_bytes()));
  Some(names)
}

/// Looks for a test without compiling the file. A wrong guess costs nothing
/// more than that.
fn may_have_tests(path: &Path) -> bool {
  fs::read(path).map_or(true, |source| has_test_words(&source))
}

/// `test "…"`, `describe "…"` or `test.word`.
fn has_test_words(source: &[u8]) -> bool {
  let text = as_text(source);
  if u32::try_from(text.len()).is_err() {
    return true;
  }
  let mut lexer = Lexer::new(&text, 0);
  // 1 after `test` or `describe`, 2 after their dot.
  let mut state = 0;
  loop {
    let token = lexer.next_token();
    if token.kind == TokenKind::Eof || token.error.is_some() {
      return false;
    }
    if (state == 1 && token.kind == TokenKind::Text) || (state == 2 && token.kind == TokenKind::Identifier) {
      return true;
    }
    state = match token.kind {
      _ if token.is_word("test") || token.is_word("describe") => 1,
      TokenKind::Dot if state == 1 => 2,
      _ => 0,
    };
  }
}

#[cfg(test)]
mod tests {
  use super::has_test_words;

  #[test]
  fn words_of_tests() {
    assert!(has_test_words(b"test \"a\" {}"));
    assert!(has_test_words(b"let a = 1; test.only \"a\" {}"));
    assert!(has_test_words(b"describe \"a\" {}"));
    assert!(!has_test_words(b"// test \"a\"\nlet test = 1; test(\"a\");"));
    assert!(!has_test_words(b"\"unterminated test \"a\""));
  }
}
