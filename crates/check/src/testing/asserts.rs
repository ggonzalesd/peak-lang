//! assert, assert.close and assert.fails.

use crate::base::missing;
use crate::state::Checker;
use peak_bytecode::program::Type;
use peak_source::{Result, Span};
use peak_syntax::ast::Expr;

impl<'t> Checker<'t> {
  pub(crate) fn assert_condition(
    &mut self,
    condition: &'t Expr,
    message: Option<&'t Expr>,
    span: Span,
  ) -> Result<()> {
    Err(missing("assert_condition"))
  }

  pub(crate) fn float_argument(&mut self, node: &'t Expr, expected: Type) -> Result<Type> {
    Err(missing("float_argument"))
  }

  pub(crate) fn assert_close(&mut self, node: &'t Expr, span: Span) -> Result<()> {
    Err(missing("assert_close"))
  }

  pub(crate) fn expected_text(&mut self, call: &'t Expr, index: usize, span: Span) -> Result<()> {
    Err(missing("expected_text"))
  }

  pub(crate) fn assert_fails(&mut self, node: &'t Expr, span: Span) -> Result<()> {
    Err(missing("assert_fails"))
  }

  /// "assert" is a normal name if the program declares it.
  pub(crate) fn is_assert(&self, node: &Expr) -> bool {
    false
  }

  /// False if the expression is not an assert.
  pub(crate) fn assertion(&mut self, node: &'t Expr) -> Result<bool> {
    Err(missing("assertion"))
  }
}
