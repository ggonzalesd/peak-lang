//! The errors of the open files, by the file where they are.

use std::collections::BTreeMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};

use peak_compiler::{Failure, compile};
use peak_source::{Diagnostic, Span};

use crate::documents::{Document, Documents};
use crate::position::{Encoding, Lines};
use crate::protocol::Problem;

/// By the identity of each file.
pub(crate) type ByFile = BTreeMap<String, Vec<Problem>>;

/// The errors of a program that starts in an open file. It always has an entry
/// for that file.
pub(crate) fn check(root: &Document, documents: &Documents, encoding: Encoding) -> ByFile {
  let mut found = ByFile::from([(root.identity.clone(), Vec::new())]);
  let mut files = documents.files(root);
  // A bug of the compiler should not close the server.
  let result = catch_unwind(AssertUnwindSafe(|| compile(root.source(), &mut files)));
  let errors = match result {
    Ok(Ok(_)) => return found,
    Ok(Err(Failure::Source(errors))) => errors,
    Ok(Err(Failure::Bytecode(error))) => vec![broken(root, error.message)],
    Err(_) => vec![broken(root, "The compiler stopped. This is a bug of Peak")],
  };
  let mut by_path: BTreeMap<&str, Vec<&Diagnostic>> = BTreeMap::new();
  for error in &errors {
    by_path.entry(&error.path).or_default().push(error);
  }
  for (path, errors) in by_path {
    let identity = if path == root.path { root.identity.clone() } else { peak_project::identity(path) };
    let open = documents.iter().find(|document| document.identity == identity);
    let text = match open {
      Some(document) => Some(document.text.to_string()),
      None => fs::read(&identity).ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned()),
    };
    if let Some(text) = text {
      let lines = Lines::new(&text, encoding);
      let shown = errors.iter().map(|error| problem(&lines, error.span, error.code, error.message.clone()));
      found.entry(identity).or_default().extend(shown);
    } else {
      // The file cannot be shown, so its errors go to the one that uses it.
      let lines = Lines::new(&root.text, encoding);
      let shown = errors.iter().map(|error| problem(&lines, Span::default(), error.code, error.to_string()));
      found.entry(root.identity.clone()).or_default().extend(shown);
    }
  }
  found
}

fn broken(root: &Document, message: &str) -> Diagnostic {
  *Diagnostic::new(Span::default(), "C900", message).in_file(root.path.clone())
}

fn problem(lines: &Lines<'_>, span: Span, code: &'static str, message: String) -> Problem {
  Problem { range: lines.range(span), severity: 1, code, source: "peak", message }
}

/// Two programs can use the same file and find the same error in it.
pub(crate) fn join(all: impl IntoIterator<Item = ByFile>) -> ByFile {
  let mut joined = ByFile::new();
  for (file, problems) in all.into_iter().flatten() {
    joined.entry(file).or_default().extend(problems);
  }
  for problems in joined.values_mut() {
    problems.sort();
    problems.dedup();
  }
  joined
}
