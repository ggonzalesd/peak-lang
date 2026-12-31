//! Calls of functions that are known.

use crate::base::missing;
use crate::functions::lookup::Method;
use crate::state::{Checker, GroupId};
use peak_bytecode::program::Type;
use peak_ir::FunctionId;
use peak_source::{Result, Span};
use peak_syntax::ast::{Expr, TypeNode};

impl<'t> Checker<'t> {
  pub(crate) fn lend(&mut self, group: GroupId, borrows: bool, function: FunctionId) {}

  pub(crate) fn closure(&mut self, ty: Type, function: FunctionId, span: Span) -> Type {
    ty
  }

  /// A method reference as a value that can be stored.
  pub(crate) fn method_value(&mut self, ty: Type, span: Span) -> Result<Type> {
    Err(missing("method_value"))
  }

  pub(crate) fn generic_call(
    &mut self,
    method: Method,
    node: &'t Expr,
    receiver: Type,
    bound: bool,
    types_node: Option<&'t TypeNode>,
    hint: Type,
  ) -> Result<Type> {
    Err(missing("generic_call"))
  }

  pub(crate) fn call_function(
    &mut self,
    function: FunctionId,
    node: &'t Expr,
    bound: bool,
    indirect: bool,
  ) -> Result<Type> {
    Err(missing("call_function"))
  }

  /// The receiver and the arguments are already on the stack.
  pub(crate) fn call_method(&mut self, method: Method, receiver: Type, span: Span) -> Result<Type> {
    Err(missing("call_method"))
  }

  pub(crate) fn prelude_function(
    &mut self,
    name: &str,
    arguments: &[Type],
    span: Span,
  ) -> Result<FunctionId> {
    Err(missing("prelude_function"))
  }

  pub(crate) fn call_prelude(&mut self, name: &str, arguments: &[Type], span: Span) -> Result<Type> {
    Err(missing("call_prelude"))
  }
}
