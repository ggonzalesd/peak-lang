//! Methods of lists and arrays.

use crate::base::missing;
use crate::state::{Chain, Checker};
use peak_bytecode::program::Type;
use peak_source::Result;
use peak_syntax::ast::Expr;

impl<'t> Checker<'t> {
  /// `EMPTY` if the method takes no function.
  pub(crate) fn list_function(&mut self, ty: Type, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    Err(missing("list_function"))
  }

  pub(crate) fn list_member(&mut self, ty: Type, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    Err(missing("list_member"))
  }
}

pub(crate) fn is_list_function(name: &str) -> bool {
  false
}

pub(crate) fn is_list_method(name: &str) -> bool {
  false
}
