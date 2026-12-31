//! Statements in order, and the values of bodies.

use crate::base::missing;
use crate::state::{Checker, Exits};
use peak_bytecode::program::Type;
use peak_source::{Result, Span};
use peak_syntax::ast::{Body, Expr, Statement};

/// A `Body`, or a single value that stands for one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BodyRef<'t> {
  pub statements: &'t [Statement],
  pub value: Option<&'t Expr>,
  pub close: Span,
}

impl<'t> From<&'t Body> for BodyRef<'t> {
  fn from(body: &'t Body) -> Self {
    Self { statements: &body.statements, value: body.value.as_deref(), close: body.close }
  }
}

impl<'t> Checker<'t> {
  /// `EMPTY` when the body always exits.
  pub(crate) fn body_value(
    &mut self,
    body: BodyRef<'t>,
    expected: Type,
    discarded: bool,
    exits: &mut Exits,
  ) -> Result<Type> {
    Err(missing("body_value"))
  }

  pub(crate) fn discard_value(&mut self, node: &'t Expr) -> Result<Exits> {
    Err(missing("discard_value"))
  }

  pub(crate) fn statement(&mut self, node: &'t Statement) -> Result<Exits> {
    Err(missing("statement"))
  }

  pub(crate) fn block(&mut self, statements: &'t [Statement]) -> Result<Exits> {
    Err(missing("block"))
  }
}
