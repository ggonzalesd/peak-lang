//! Finds functions and methods, and records their uses.

use crate::base::missing;
use crate::state::Checker;
use peak_bytecode::program::{Type, types};
use peak_ir::FunctionId;
use peak_source::{Result, Span};

/// A method with the type arguments known from its receiver. If it has more
/// parameters of its own, they are inferred at the call.
#[derive(Clone, Debug)]
pub(crate) struct Method {
  pub function: FunctionId,
  pub known: Vec<Type>,
}

impl<'t> Checker<'t> {
  pub(crate) fn find_function(&self, owner: Type, name: &str) -> Option<FunctionId> {
    None
  }

  pub(crate) fn find_method(&mut self, owner: Type, name: &str) -> Result<Option<Method>> {
    Err(missing("find_method"))
  }

  pub(crate) fn check_receiver(&mut self, ty: Type, function: FunctionId, span: Span) -> Result<()> {
    Err(missing("check_receiver"))
  }

  pub(crate) fn use_function(&mut self, function: FunctionId, span: Span) {}

  /// Without the receiver if it is bound.
  pub(crate) fn signature_type(&mut self, function: FunctionId, bound: bool) -> Type {
    types::EMPTY
  }

  pub(crate) fn find_prelude(&mut self, name: &str) -> Option<FunctionId> {
    None
  }

  pub(crate) fn is_declared(&self, owner: Type, name: &str) -> bool {
    false
  }
}
