//! What a name means: a variable, a function, a type or a stream.

use crate::base::missing;
use crate::state::{Chain, Checker};
use peak_bytecode::program::Type;
use peak_source::{Result, Span};
use peak_syntax::ast::Expr;

impl<'t> Checker<'t> {
  pub(crate) fn stream_method(&mut self, name: &str, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    Err(missing("stream_method"))
  }

  pub(crate) fn conversion(&mut self, to: Type, call: &'t Expr) -> Result<Type> {
    Err(missing("conversion"))
  }

  pub(crate) fn number_member(&mut self, ty: Type, chain: &mut Chain<'t>, after: Span) -> Result<Type> {
    Err(missing("number_member"))
  }

  pub(crate) fn name_expression(&mut self, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    Err(missing("name_expression"))
  }
}

pub(crate) fn contains_all(from: Type, to: Type) -> bool {
  false
}
