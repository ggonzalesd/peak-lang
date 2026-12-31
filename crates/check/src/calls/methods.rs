//! Method calls and method references.

use crate::base::missing;
use crate::state::{Chain, Checker};
use peak_bytecode::program::Type;
use peak_source::Result;
use peak_syntax::ast::Expr;

impl<'t> Checker<'t> {
  /// An operator of a basic type, by its method name. `EMPTY` if it is not one.
  pub(crate) fn builtin_method(&mut self, ty: Type, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    Err(missing("builtin_method"))
  }

  /// An open receiver is a generic type with unknown arguments.
  pub(crate) fn method_call(
    &mut self,
    receiver: Type,
    open: bool,
    node: &'t Expr,
    bound: bool,
    chain: &mut Chain<'t>,
  ) -> Result<Type> {
    Err(missing("method_call"))
  }
}
