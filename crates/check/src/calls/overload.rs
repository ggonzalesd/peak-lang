//! Methods of operators and methods that several impls give.

use crate::base::missing;
use crate::functions::lookup::Method;
use crate::interfaces::implementations::Found;
use crate::state::{Checker, InterfaceId, Literal};
use peak_bytecode::program::Type;
use peak_source::Result;
use peak_syntax::ast::Expr;

/// A method that an operator or a name can mean, with the arguments of its
/// interface.
#[derive(Clone, Debug)]
pub(crate) struct Choice {
  pub method: Method,
  pub arguments: Vec<Type>,
}

impl<'t> Checker<'t> {
  pub(crate) fn add_choice(
    &mut self,
    choices: &mut Vec<Choice>,
    ty: Type,
    interface: InterfaceId,
    found: &Found,
    name: &str,
  ) -> Result<()> {
    Err(missing("add_choice"))
  }

  /// The impls of a standard interface that a program wrote for the type.
  pub(crate) fn operator_methods(&mut self, ty: Type, name: &str) -> Result<Vec<Choice>> {
    Err(missing("operator_methods"))
  }

  pub(crate) fn named_methods(&mut self, ty: Type, name: &str) -> Result<Vec<Choice>> {
    Err(missing("named_methods"))
  }

  pub(crate) fn accepts(&self, wanted: Type, actual: Type, source: Literal, adapted: bool) -> bool {
    false
  }

  /// The number of choices if none takes the value.
  pub(crate) fn choose(&self, choices: &[Choice], actual: Type, source: Literal) -> usize {
    choices.len()
  }

  pub(crate) fn overloaded_call(
    &mut self,
    choices: &[Choice],
    node: &'t Expr,
    receiver: Type,
    bound: bool,
  ) -> Result<Type> {
    Err(missing("overloaded_call"))
  }
}
