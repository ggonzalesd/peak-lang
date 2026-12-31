//! A match on the variants of an enum.

use crate::base::missing;
use crate::state::{Checker, Exits};
use peak_bytecode::program::Type;
use peak_source::Result;
use peak_syntax::ast::{Body, Expr};

impl<'t> Checker<'t> {
  pub(crate) fn arm_value(
    &mut self,
    body: &'t Body,
    result: Type,
    discarded: bool,
    exits: &mut Exits,
  ) -> Result<Type> {
    Err(missing("arm_value"))
  }

  /// `EMPTY` if nobody uses the value.
  pub(crate) fn match_type(&self, node: &'t Expr, result: Type, discarded: bool) -> Result<Type> {
    Err(missing("match_type"))
  }

  pub(crate) fn match_expression(
    &mut self,
    node: &'t Expr,
    discarded: bool,
    exits: &mut Exits,
  ) -> Result<Type> {
    Err(missing("match_expression"))
  }

  pub(crate) fn match_value(&mut self, node: &'t Expr, discarded: bool, exits: &mut Exits) -> Result<Type> {
    Err(missing("match_value"))
  }
}
