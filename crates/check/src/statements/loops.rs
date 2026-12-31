//! Loops and the jumps out of them.

use crate::base::missing;
use crate::functions::lookup::Method;
use crate::state::{Checker, Exits};
use peak_bytecode::program::Type;
use peak_ir::Region;
use peak_source::{Result, Span};
use peak_syntax::ast::{Loop, Name, Statement};

/// The start of a loop over an `Iterator`. The body of the loop goes in the
/// branch that has an item.
#[derive(Debug)]
pub(crate) struct IteratorLoop {
  /// The instructions of the loop before that branch.
  pub head: Region,
  pub item: Type,
}

impl<'t> Checker<'t> {
  /// The number of loops if no loop has the label.
  pub(crate) fn label_distance(&self, label: &str) -> usize {
    0
  }

  pub(crate) fn iterator_method(&mut self, source: &mut Type, span: Span) -> Result<Option<Method>> {
    Err(missing("iterator_method"))
  }

  pub(crate) fn visit_iterator(&mut self, next: Method, iterator: Type, span: Span) -> Result<IteratorLoop> {
    Err(missing("visit_iterator"))
  }

  pub(crate) fn repetition(
    &mut self,
    node: &'t Loop,
    start: Span,
    tested: Option<&'t Statement>,
  ) -> Result<Exits> {
    Err(missing("repetition"))
  }

  pub(crate) fn loop_exit(&mut self, label: Option<&'t Name>, stop: bool, start: Span) -> Result<Exits> {
    Err(missing("loop_exit"))
  }
}
