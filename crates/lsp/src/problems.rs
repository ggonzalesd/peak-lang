//! The errors of the open files, by the file where they are.

use std::collections::BTreeMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};

use peak_compiler::{Examined, Failure, examine};
use peak_source::{Diagnostic, Span};

use crate::documents::{Document, Documents};
use crate::position::{Encoding, Lines};
use crate::protocol::Problem;

// The numbers of the protocol.
const ERROR: u8 = 1;
const WARNING: u8 = 2;
const UNNECESSARY: u8 = 1;
const DEPRECATED: u8 = 2;

/// By the identity of each file.
pub(crate) type ByFile = BTreeMap<String, Vec<Problem>>;

/// The errors of a program that starts in an open file. It always has an entry
/// for that file.
pub(crate) fn check(root: &Document, documents: &Documents, encoding: Encoding) -> ByFile {
  let mut found = ByFile::from([(root.identity.clone(), Vec::new())]);
  let mut files = documents.files(root);
  // A bug of the compiler should not close the server.
  let result = catch_unwind(AssertUnwindSafe(|| examine(root.source(), &mut files)));
  let mut errors = Vec::new();
  match result {
    Ok(Examined { program, warnings }) => {
      match program {
        Ok(_) => {}
        Err(Failure::Source(found)) => errors = found,
        Err(Failure::Bytecode(error)) => errors.push(broken(root, error.message)),
      }
      // The other files show their warnings when they are open.
      errors.extend(warnings.into_iter().filter(|warning| warning.path == root.path));
    }
    Err(_) => errors.push(broken(root, "The compiler stopped. This is a bug of Peak")),
  }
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
      let shown = errors.iter().map(|error| problem(&lines, error.span, error, error.message.clone()));
      found.entry(identity).or_default().extend(shown);
    } else {
      // The file cannot be shown, so its errors go to the one that uses it.
      let lines = Lines::new(&root.text, encoding);
      let shown = errors.iter().map(|error| problem(&lines, Span::default(), error, error.to_string()));
      found.entry(root.identity.clone()).or_default().extend(shown);
    }
  }
  found
}

impl Problem {
  pub(crate) fn is_error(&self) -> bool {
    self.severity == ERROR
  }
}

fn broken(root: &Document, message: &str) -> Diagnostic {
  *Diagnostic::new(Span::default(), "C900", message).in_file(root.path.clone())
}

fn problem(lines: &Lines<'_>, span: Span, error: &Diagnostic, message: String) -> Problem {
  let severity = if error.is_warning() { WARNING } else { ERROR };
  // An editor crosses out what is deprecated and fades what nobody uses.
  let tags: &[u8] = match error.code {
    "W001" => &[DEPRECATED],
    "W005" => &[UNNECESSARY],
    _ => &[],
  };
  Problem { range: lines.range(span), severity, code: error.code, source: "peak", message, tags }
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
