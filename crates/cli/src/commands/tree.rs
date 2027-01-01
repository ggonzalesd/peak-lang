//! `check` and `fmt --check` of every file in a folder.

use std::ffi::OsStr;

use peak_project::{Files, Project, identity};
use peak_source::{Diagnostic, Source};

use super::{NOT_FORMATTED, Unformatted, formatted, print_error, report, report_all};
use crate::Status;
use crate::compile::{self, Failure, RootError};
use crate::diagnostics::Stream;
use crate::folders::{Found, sources};

/// What the files have, each problem once. Many files can import a wrong one.
#[derive(Default)]
struct Problems(Vec<Diagnostic>);

impl Problems {
  fn add(&mut self, found: Vec<Diagnostic>) {
    for problem in found {
      // The number of a file depends on which one was opened first.
      let same = |known: &Diagnostic| {
        (known.span.line, known.span.column, known.code)
          == (problem.span.line, problem.span.column, problem.code)
          && (known.path == problem.path || identity(&known.path) == identity(&problem.path))
          && known.message == problem.message
      };
      if !self.0.iter().any(same) {
        self.0.push(problem);
      }
    }
  }
}

pub(super) fn check(folder: &OsStr) -> Status {
  let (mut errors, mut warnings) = (Problems::default(), Problems::default());
  let status = each(folder, |path, mut source, files, failed| {
    source.tests = true;
    let compile::Examined { program, warnings: mut found } = compile::examine(source, files);
    found.retain(|warning| !files.project.is_downloaded(&warning.path));
    warnings.add(found);
    match program {
      Ok(_) => {}
      Err(Failure::Source(found)) => errors.add(found),
      Err(Failure::Bytecode(error)) => {
        print_error(format_args!("{path}: verify (byte {}): {}", error.offset, error.message));
        *failed = true;
      }
    }
  });
  finish(status, &errors, &warnings)
}

pub(super) fn check_format(folder: &OsStr) -> Status {
  let mut errors = Problems::default();
  let status = each(folder, |path, source, files, failed| match formatted(source, files) {
    Ok(formatted) if formatted.same => {}
    Ok(_) => {
      report(path, "fmt", NOT_FORMATTED);
      *failed = true;
    }
    Err(Unformatted::Source(found)) => errors.add(found),
    Err(Unformatted::Other(message)) => {
      report(path, "fmt", message);
      *failed = true;
    }
  });
  finish(status, &errors, &Problems::default())
}

/// Opens each file. `work` says in its last argument if the file is wrong and
/// it already showed why.
fn each(folder: &OsStr, mut work: impl FnMut(&str, Source, &mut Files, &mut bool)) -> Status {
  let Found { files: paths, unreadable } = sources(folder);
  let mut failed = !unreadable.is_empty();
  for folder in &unreadable {
    report(&folder.to_string_lossy(), "I/O", "Cannot read folder");
  }
  if paths.is_empty() && !failed {
    return report(&folder.to_string_lossy(), "I/O", "No .peak files found");
  }
  let mut files = Files::new(Project::new());
  for path in &paths {
    let shown = path.to_string_lossy();
    let opened = match path.to_str() {
      Some(path) => files.open_root(path).map_err(RootError::from),
      None => Err(RootError::Missing),
    };
    match opened {
      Ok(source) => work(&shown, source, &mut files, &mut failed),
      Err(problem) => {
        failed = true;
        match problem {
          RootError::Missing => {
            report(&shown, "I/O", "Cannot open input file");
          }
          RootError::Unreadable => report_all(Stream::Errors, &[*compile::read_error(&shown)]),
          RootError::Explained(error) => report_all(Stream::Errors, &[*error]),
        }
      }
    }
  }
  if failed { Status::Failure } else { Status::Success }
}

/// The errors go last, where they are seen.
fn finish(status: Status, errors: &Problems, warnings: &Problems) -> Status {
  report_all(Stream::Errors, &warnings.0);
  report_all(Stream::Errors, &errors.0);
  if errors.0.is_empty() { status } else { Status::Failure }
}
