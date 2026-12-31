//! The first part of an expression.

use crate::base::missing;
use crate::state::{Chain, Checker};
use peak_bytecode::program::Type;
use peak_source::Result;
use peak_syntax::ast::Expr;

impl<'t> Checker<'t> {
  pub(crate) fn primary(&mut self, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    Err(missing("primary"))
  }
}
