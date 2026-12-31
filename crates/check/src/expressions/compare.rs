//! Comparisons of values that the VM cannot compare on its own.

use crate::base::missing;
use crate::state::Checker;
use peak_bytecode::program::Type;
use peak_source::{Result, Span};
use peak_syntax::ast::{BinaryOperator, Expr};

impl<'t> Checker<'t> {
  pub(crate) fn compare(
    &mut self,
    left: Type,
    operator: BinaryOperator,
    right: &'t Expr,
    mark: Span,
  ) -> Result<Type> {
    Err(missing("compare"))
  }
}
