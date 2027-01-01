//! `check` of a file, and `check` and `fmt --check` of every file in a folder.

use std::ffi::OsStr;

use peak_bytecode::program::Program;
use peak_project::{Files, Project};
use peak_source::Source;

use super::problems::{Problems, Shown};
use super::{NOT_FORMATTED, Unformatted, formatted};
use crate::Status;
use crate::compile::{self, Failure, RootError};
use crate::folders::{Found, sources};

pub(super) fn check(path: &OsStr, shown: Shown) -> Status {
  let mut problems = Problems::default();
  if super::is_folder(path) {
    each(path, &mut problems, check_source);
  } else if path.as_encoded_bytes().ends_with(b".peakc") {
    check_bytecode(path, &mut problems);
  } else {
    open(path, &mut Files::new(Project::new()), &mut problems, &mut check_source);
  }
  problems.show(shown)
}

fn check_source(path: &str, mut source: Source, files: &mut Files, problems: &mut Problems) {
  source.tests = true;
  let compile::Examined { program, mut warnings } = compile::examine(source, files);
  warnings.retain(|warning| !files.project.is_downloaded(&warning.path));
  problems.warnings(warnings);
  if let Err(failure) = program {
    add_failure(path, failure, problems);
  }
}

fn add_failure(path: &str, failure: Failure, problems: &mut Problems) {
  match failure {
    Failure::Source(found) => problems.errors(found),
    Failure::Bytecode(error) => {
      problems.other(path, "verify", std::format!("(byte {}): {}", error.offset, error.message));
    }
  }
}

fn check_bytecode(argument: &OsStr, problems: &mut Problems) {
  let path = argument.to_string_lossy();
  let opened = argument.to_str().ok_or(RootError::Missing);
  match opened.and_then(|path| Files::new(Project::new()).open_root(path).map_err(RootError::from)) {
    Ok(source) => match Program::load(&source.text) {
      Ok(program) => {
        if let Err(failure) = compile::accept(program) {
          add_failure(&path, failure, problems);
        }
      }
      Err(message) => problems.other(&path, "bytecode", message),
    },
    Err(RootError::Missing) => problems.other(&path, "I/O", "Cannot open input file"),
    Err(RootError::Unreadable) => problems.other(&path, "bytecode", "Invalid bytecode header"),
    Err(RootError::Explained(error)) => problems.errors(vec![*error]),
  }
}

pub(super) fn check_format(folder: &OsStr) -> Status {
  let mut problems = Problems::default();
  each(folder, &mut problems, |path, source, files, problems| match formatted(source, files) {
    Ok(formatted) if formatted.same => {}
    Ok(_) => problems.other(path, "fmt", NOT_FORMATTED),
    Err(Unformatted::Source(found)) => problems.errors(found),
    Err(Unformatted::Other(message)) => problems.other(path, "fmt", message),
  });
  problems.show(Shown::default())
}

fn each(
  folder: &OsStr,
  problems: &mut Problems,
  mut work: impl FnMut(&str, Source, &mut Files, &mut Problems),
) {
  let Found { files: paths, unreadable } = sources(folder);
  for folder in &unreadable {
    problems.other(&folder.to_string_lossy(), "I/O", "Cannot read folder");
  }
  if paths.is_empty() && unreadable.is_empty() {
    return problems.other(&folder.to_string_lossy(), "I/O", "No .peak files found");
  }
  let mut files = Files::new(Project::new());
  for path in &paths {
    open(path, &mut files, problems, &mut work);
  }
}

fn open(
  path: &OsStr,
  files: &mut Files,
  problems: &mut Problems,
  work: &mut impl FnMut(&str, Source, &mut Files, &mut Problems),
) {
  let shown = path.to_string_lossy();
  // A name that is not UTF-8 cannot be opened.
  let opened = match path.to_str() {
    Some(path) => files.open_root(path).map_err(RootError::from),
    None => Err(RootError::Missing),
  };
  match opened {
    Ok(source) => work(&shown, source, files, problems),
    Err(RootError::Missing) => problems.other(&shown, "I/O", "Cannot open input file"),
    Err(RootError::Unreadable) => problems.errors(vec![*compile::read_error(&shown)]),
    Err(RootError::Explained(error)) => problems.errors(vec![*error]),
  }
}
