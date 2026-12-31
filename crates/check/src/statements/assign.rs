//! Assignments to variables and fields.

use crate::base::missing;
use crate::state::Checker;
use peak_source::{Result, Span};
use peak_syntax::ast::{BinaryOperator, Expr, Transfer};

/// The parts of an assignment statement.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Assignment<'t> {
  pub target: &'t Expr,
  pub operator: Option<BinaryOperator>,
  pub mark: Span,
  pub value: &'t Transfer,
}

impl<'t> Checker<'t> {
  pub(crate) fn assign_field(&mut self, node: Assignment<'t>) -> Result<()> {
    Err(missing("assign_field"))
  }

  pub(crate) fn assign_variable(&mut self, node: Assignment<'t>) -> Result<()> {
    Err(missing("assign_variable"))
  }

  pub(crate) fn assignment(&mut self, node: Assignment<'t>) -> Result<()> {
    Err(missing("assignment"))
  }
}
