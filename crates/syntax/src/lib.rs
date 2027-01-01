//! Turns the text of a program into a syntax tree.

pub mod ast;
mod derive;
pub mod docs;
pub mod foreign;
pub mod lexer;
mod modules;
mod parser;

pub use modules::{Export, Found, Loaded, declares, find_export, load_modules};
pub use parser::skip_binding;

use peak_source::{Diagnostic, Span, clip};

/// The stack that a thread needs to read any program. The parser is recursive
/// and the limits of the language allow about 8000 expressions inside each
/// other, which do not fit in the stack of a main thread. A debug build needs
/// about 160 MiB and an optimized one 50 MiB. Only what is used takes memory.
pub const STACK_SIZE: usize = 256 << 20;

/// An error at a span. Messages have the same size limit as in any diagnostic.
pub(crate) fn error(span: Span, code: &'static str, message: impl Into<String>) -> Box<Diagnostic> {
  let message = message.into();
  Diagnostic::new(span, code, clip(&message, 255))
}
