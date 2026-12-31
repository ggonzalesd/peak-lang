//! Types that implement an interface for the tests.

use crate::base::missing;
use crate::state::{Bound, Checker};
use peak_bytecode::program::Type;
use peak_ir::FunctionId;
use peak_source::{Result, Span};
use peak_syntax::ast::Expr;

impl<'t> Checker<'t> {
  /// The values of `mock.each([...])`.
  pub(crate) fn each_response(&self, value: &'t Expr) -> Result<Option<&'t Expr>> {
    Err(missing("each_response"))
  }

  pub(crate) fn prelude_type(&mut self, name: &str, arguments: &[Type], span: Span) -> Result<Type> {
    Err(missing("prelude_type"))
  }

  pub(crate) fn mock_method(
    &mut self,
    wanted: FunctionId,
    bound: &Bound,
    this: Type,
    span: Span,
  ) -> Result<Type> {
    Err(missing("mock_method"))
  }

  pub(crate) fn mock_type(&mut self, bound: &Bound, answered: &[bool], span: Span) -> Result<Type> {
    Err(missing("mock_type"))
  }

  pub(crate) fn mock_field(&mut self, ty: Type, value: Option<&'t Expr>, span: Span) -> Result<()> {
    Err(missing("mock_field"))
  }

  pub(crate) fn mock_literal(&mut self, node: &'t Expr) -> Result<Type> {
    Err(missing("mock_literal"))
  }
}
