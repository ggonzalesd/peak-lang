//! Anonymous functions.

use crate::base::missing;
use crate::state::Checker;
use peak_bytecode::program::Type;
use peak_source::{Result, Span};
use peak_syntax::ast::{Expr, Lambda};

impl<'t> Checker<'t> {
  /// What a value of an anonymous function should be.
  pub(crate) fn lambda_context(&mut self, value: &'t Expr) -> Result<Type> {
    Err(missing("lambda_context"))
  }

  /// The type that it returns, from its first value.
  pub(crate) fn lambda_result(&mut self, ty: Type, span: Span) -> Result<Type> {
    Err(missing("lambda_result"))
  }

  pub(crate) fn lambda_body(&mut self, lambda: &'t Lambda) -> Result<()> {
    Err(missing("lambda_body"))
  }

  /// `known` has the parameters and the result that the context gives.
  pub(crate) fn lambda(&mut self, node: &'t Expr, known: Option<&[Type]>) -> Result<Type> {
    Err(missing("lambda"))
  }
}
