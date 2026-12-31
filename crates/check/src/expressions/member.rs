//! What follows a value: a field, a method, a position or a call.

use crate::base::missing;
use crate::calls::overload::Choice;
use crate::functions::lookup::Method;
use crate::state::{Chain, Checker};
use peak_bytecode::program::Type;
use peak_bytecode::text::TextMethod;
use peak_source::Result;
use peak_syntax::ast::{Expr, Name};

impl<'t> Checker<'t> {
  pub(crate) fn text_member(&mut self, name: &Name, chain: &mut Chain<'t>) -> Result<Type> {
    Err(missing("text_member"))
  }

  pub(crate) fn index_operand(&mut self, node: &'t Expr) -> Result<()> {
    Err(missing("index_operand"))
  }

  pub(crate) fn known_position(&self, ty: Type, node: &'t Expr) -> Result<bool> {
    Err(missing("known_position"))
  }

  /// Evaluates the key and picks the impl that takes it.
  pub(crate) fn key_method(
    &mut self,
    ty: Type,
    choices: &[Choice],
    node: &'t Expr,
    key: &mut Type,
  ) -> Result<(Method, usize)> {
    Err(missing("key_method"))
  }

  pub(crate) fn index_value(&mut self, ty: Type, node: &'t Expr) -> Result<Type> {
    Err(missing("index_value"))
  }

  pub(crate) fn is_mock(&self, ty: Type) -> bool {
    false
  }

  pub(crate) fn member(&mut self, ty: Type, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    Err(missing("member"))
  }

  pub(crate) fn call_value(&mut self, ty: Type, node: &'t Expr) -> Result<Type> {
    Err(missing("call_value"))
  }
}

pub(crate) fn is_position(name: &Name) -> bool {
  false
}

pub(crate) fn text_method(name: &str) -> Option<(usize, &'static TextMethod)> {
  None
}
