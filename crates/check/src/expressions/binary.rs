//! Binary and logical operators.

use crate::base::missing;
use crate::state::Checker;
use peak_bytecode::program::Type;
use peak_source::{Result, Span};
use peak_syntax::ast::{BinaryOperator, Expr};

impl<'t> Checker<'t> {
  pub(crate) fn arithmetic(
    &mut self,
    left: Type,
    right: Type,
    operator: BinaryOperator,
    span: Span,
  ) -> Result<Type> {
    Err(missing("arithmetic"))
  }

  pub(crate) fn logical(
    &mut self,
    left: Type,
    operator: BinaryOperator,
    right: &'t Expr,
    mark: Span,
  ) -> Result<Type> {
    Err(missing("logical"))
  }

  /// The left side starts at `first` in the region.
  pub(crate) fn binary(
    &mut self,
    left: Type,
    operator: BinaryOperator,
    right: &'t Expr,
    mark: Span,
    first: usize,
    constant: &mut bool,
  ) -> Result<Type> {
    Err(missing("binary"))
  }

  /// The value of `a += b`, with `a` already on the stack.
  pub(crate) fn compound(
    &mut self,
    left: Type,
    operator: BinaryOperator,
    value: &'t Expr,
    mark: Span,
  ) -> Result<Type> {
    Err(missing("compound"))
  }
}

pub(crate) fn require_same_number(left: Type, right: Type, operator: &str, span: Span) -> Result<()> {
  Err(missing("require_same_number"))
}
