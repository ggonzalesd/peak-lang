//! Conditions that depend on functions checked later.

use crate::base::missing;
use crate::state::{Checker, Deferred, Requirement};
use peak_ir::FunctionId;
use peak_source::{Result, Span};
use peak_syntax::ast::Text;

impl<'t> Checker<'t> {
  pub(crate) fn defer(&mut self, requirement: Requirement, span: Span, name: Text) {}

  pub(crate) fn combine_calls(&mut self, function: FunctionId) -> bool {
    false
  }

  pub(crate) fn satisfied(&self, condition: &Deferred) -> bool {
    true
  }

  pub(crate) fn check_deferred(&mut self) -> Result<()> {
    Err(missing("check_deferred"))
  }

  /// Decides which captured variables need a record.
  pub(crate) fn finish_environments(&mut self) {}
}

pub(crate) fn precedes(a: Span, b: Span) -> bool {
  false
}
