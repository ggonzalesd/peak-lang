//! From a source to a program that the machine can run.

use peak_bytecode::program::Program;
use peak_bytecode::verify::{Verified, VerifyError, verify};
use peak_source::{Diagnostic, Loader, OpenError, Source, Span};

/// Why there is no program.
#[derive(Debug)]
pub enum Failure {
  /// An error of the compiler, with its path.
  Source(Box<Diagnostic>),
  /// The bytecode is not valid.
  Bytecode(VerifyError),
}

/// Why the first file of a program could not be opened.
#[derive(Debug)]
pub enum RootError {
  /// It does not exist or cannot be opened.
  Missing,
  /// It can be opened and not read, such as a folder.
  Unreadable,
  Explained(Box<Diagnostic>),
}

impl From<OpenError> for RootError {
  fn from(error: OpenError) -> Self {
    match error {
      OpenError::Missing => Self::Missing,
      OpenError::Unreadable => Self::Unreadable,
      OpenError::Explained(problem) => Self::Explained(problem),
    }
  }
}

/// The error of a root file that cannot be read.
pub fn read_error(path: &str) -> Box<Diagnostic> {
  Diagnostic::new(Span::default(), "C900", "Read error").in_file(path)
}

/// An error that no one gave a file is in the one of its span, or in the first.
fn located(mut problem: Box<Diagnostic>, root: &str) -> Box<Diagnostic> {
  if problem.path.is_empty() {
    root.clone_into(&mut problem.path);
  }
  problem
}

/// Loads, checks and generates. `source.tests` keeps the tests.
pub fn compile(source: Source, loader: &mut dyn Loader) -> Result<Verified, Failure> {
  let root = source.path.clone();
  let fail = |problem| Failure::Source(located(problem, &root));
  let tree = peak_syntax::load_modules(source, loader, peak_std::source).map_err(fail)?;
  let module = peak_check::check(&tree, peak_std::find_native).map_err(fail)?;
  let program = peak_codegen::generate(&module).map_err(fail)?;
  accept(program)
}

/// Verifies a program, from the compiler or from a file.
pub fn accept(program: Program) -> Result<Verified, Failure> {
  verify(program, peak_std::find_native).map_err(Failure::Bytecode)
}

/// Only finds syntax errors and imports that do not exist, as `fmt` needs.
pub fn check_syntax(source: Source, loader: &mut dyn Loader) -> Result<(), Box<Diagnostic>> {
  let root = source.path.clone();
  peak_syntax::check_syntax(source, loader, peak_std::source).map_err(|problem| located(problem, &root))
}
