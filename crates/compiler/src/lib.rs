//! From a source to a program that the machine can run.

use peak_bytecode::program::Program;
use peak_bytecode::verify::{Verified, VerifyError, verify};
use peak_source::{Diagnostic, Loader, OpenError, Source, Span};
use peak_syntax::Loaded;
use peak_syntax::ast::Tree;

/// Why there is no program.
#[derive(Debug)]
pub enum Failure {
  /// The errors of the source, with their paths. There is at least one.
  Source(Vec<Diagnostic>),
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

/// An error that no one gave a file is in the first one.
fn located(mut problems: Vec<Diagnostic>, root: &str) -> Vec<Diagnostic> {
  for problem in &mut problems {
    if problem.path.is_empty() {
      root.clone_into(&mut problem.path);
    }
  }
  problems
}

/// Loads, checks and generates. `source.tests` keeps the tests.
pub fn compile(source: Source, loader: &mut dyn Loader) -> Result<Verified, Failure> {
  let root = source.path.clone();
  let loaded = peak_syntax::load_modules(source, loader, peak_std::source);
  generate(loaded, &root).1
}

/// The program, and the warnings that it also has with errors.
pub struct Examined {
  pub program: Result<Verified, Failure>,
  pub warnings: Vec<Diagnostic>,
}

/// Compiles and also looks for warnings, which running a program does not need.
pub fn examine(source: Source, loader: &mut dyn Loader) -> Examined {
  let root = source.path.clone();
  let loaded = peak_syntax::load_modules(source, loader, peak_std::source);
  let (tree, program) = generate(loaded, &root);
  let names = peak_check::explore(&tree, peak_std::find_native);
  Examined { program, warnings: peak_check::warnings(&tree, &names) }
}

fn generate(loaded: Loaded, root: &str) -> (Tree, Result<Verified, Failure>) {
  let Loaded { tree, problems, .. } = loaded;
  let program = translate(&tree, problems, root);
  (tree, program)
}

fn translate(tree: &Tree, problems: Vec<Diagnostic>, root: &str) -> Result<Verified, Failure> {
  let fail = |problems| Failure::Source(located(problems, root));
  // A statement that was not read could be what the rest needs.
  if !problems.is_empty() {
    return Err(fail(problems));
  }
  let module = peak_check::check(tree, peak_std::find_native).map_err(fail)?;
  let program = peak_codegen::generate(&module).map_err(|problem| fail(vec![*problem]))?;
  accept(program)
}

/// Verifies a program, from the compiler or from a file.
pub fn accept(program: Program) -> Result<Verified, Failure> {
  verify(program, peak_std::find_native).map_err(Failure::Bytecode)
}

/// Only finds syntax errors and imports that do not exist, as `fmt` needs.
pub fn check_syntax(source: Source, loader: &mut dyn Loader) -> Result<(), Vec<Diagnostic>> {
  let root = source.path.clone();
  let problems = peak_syntax::load_modules(source, loader, peak_std::source).problems;
  if problems.is_empty() { Ok(()) } else { Err(located(problems, &root)) }
}
