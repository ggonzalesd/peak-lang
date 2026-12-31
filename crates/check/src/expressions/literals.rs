//! Literal numbers that adapt to their context, tuples, lists and fills.

use crate::base::missing;
use crate::state::{Checker, Literal};
use peak_bytecode::program::Type;
use peak_source::Result;
use peak_syntax::ast::Expr;

impl<'t> Checker<'t> {
  /// Changes the type of a literal and of the operations inside it.
  pub(crate) fn adapt(&mut self, ty: Type, source: Literal, expected: Type) -> Result<Type> {
    Err(missing("adapt"))
  }

  pub(crate) fn unify(
    &mut self,
    left: &mut Type,
    first: Literal,
    right: &mut Type,
    second: Literal,
  ) -> Result<()> {
    Err(missing("unify"))
  }

  pub(crate) fn tuple_literal(&mut self, node: &'t Expr, expected: Type) -> Result<Type> {
    Err(missing("tuple_literal"))
  }

  pub(crate) fn list_literal(&mut self, node: &'t Expr, expected: Type) -> Result<Type> {
    Err(missing("list_literal"))
  }

  pub(crate) fn is_mutable(&self, ty: Type, seen: &mut [bool]) -> bool {
    false
  }

  pub(crate) fn fill_literal(&mut self, node: &'t Expr, expected: Type) -> Result<Type> {
    Err(missing("fill_literal"))
  }

  /// The value is a record that nobody else has.
  pub(crate) fn fresh(&mut self, ty: Type) -> Type {
    ty
  }
}
