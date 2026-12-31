//! Finds the type arguments of a call or a literal from its values.

use crate::base::missing;
use crate::state::{Checker, GroupId, Scope};
use peak_bytecode::program::{Type, types};
use peak_source::{Result, Span};
use peak_syntax::ast::{Expr, TypeNode};

#[derive(Clone, Debug, Default)]
pub(crate) struct Inference {
  pub scope: Scope,
  /// `EMPTY` while unknown.
  pub types: Vec<Type>,
  /// A type from the context or from a literal number gives way to others.
  pub weak: Vec<bool>,
}

impl<'t> Checker<'t> {
  pub(crate) fn same_shape(&self, a: Type, b: Type) -> bool {
    false
  }

  pub(crate) fn infer(&self, inference: &mut Inference, pattern: Type, actual: Type, weak: bool) {}

  /// `EMPTY` while some parameter is unknown.
  pub(crate) fn substitute(&mut self, inference: &Inference, ty: Type, span: Span) -> Result<Type> {
    Err(missing("substitute"))
  }

  pub(crate) fn replace(&mut self, scope: &Scope, arguments: &[Type], ty: Type, span: Span) -> Result<Type> {
    Err(missing("replace"))
  }

  pub(crate) fn infer_from_bounds(&mut self, inference: &mut Inference) -> Result<()> {
    Err(missing("infer_from_bounds"))
  }

  /// The group of the value has not escaped yet.
  pub(crate) fn inferred_value(
    &mut self,
    inference: &mut Inference,
    value: &'t Expr,
    pattern: Type,
  ) -> Result<(Type, GroupId)> {
    Err(missing("inferred_value"))
  }

  pub(crate) fn require_inferred(&mut self, inference: &mut Inference, name: &str, span: Span) -> Result<()> {
    Err(missing("require_inferred"))
  }

  pub(crate) fn explicit_types(
    &mut self,
    inference: &mut Inference,
    node: Option<&'t TypeNode>,
    known: usize,
  ) -> Result<()> {
    Err(missing("explicit_types"))
  }
}

pub(crate) fn start_inference(scope: Scope) -> Inference {
  Inference { scope, ..Inference::default() }
}

pub(crate) fn parameter_index(inference: &Inference, ty: Type) -> Option<usize> {
  None
}
