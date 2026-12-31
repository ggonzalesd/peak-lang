//! An expression and the chain of parts that continue it.

use crate::base::missing;
use crate::state::{Chain, Checker, GroupId};
use peak_bytecode::program::{Type, types};
use peak_source::{Result, Span};
use peak_syntax::ast::Expr;

/// The parts that continue an expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChainKind {
  Member,
  Index,
  Call,
  Await,
  Unwrap,
  Propagate,
  Catch,
  Binary,
}

impl<'t> Checker<'t> {
  pub(crate) fn expected_expression(&mut self, expr: &'t Expr, expected: Type) -> Result<Type> {
    Err(missing("expected_expression"))
  }

  pub(crate) fn as_expected(&mut self, result: Type, expected: Type, span: Span) -> Result<Type> {
    Err(missing("as_expected"))
  }

  /// Like `expected_expression`, but the group of the value does not escape.
  pub(crate) fn expression_value(&mut self, expr: &'t Expr, expected: Type) -> Result<(Type, GroupId)> {
    Err(missing("expression_value"))
  }

  /// What the context expects, if the chain ends here.
  pub(crate) fn final_type(&self, chain: &Chain) -> Type {
    types::EMPTY
  }

  pub(crate) fn expression(&mut self, expr: &'t Expr) -> Result<Type> {
    Err(missing("expression"))
  }
}

pub(crate) fn upcoming<'t>(chain: &Chain<'t>, kind: ChainKind) -> Option<&'t Expr> {
  None
}

pub(crate) fn require<'t>(
  chain: &mut Chain<'t>,
  kind: ChainKind,
  span: Span,
  expected: char,
) -> Result<&'t Expr> {
  Err(missing("require"))
}
