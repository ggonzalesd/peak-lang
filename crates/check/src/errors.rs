//! Catch, unwrap and the propagation of errors.

use crate::base::missing;
use crate::state::Checker;
use crate::statements::blocks::BodyRef;
use peak_bytecode::program::Type;
use peak_source::{Result, Span};
use peak_syntax::ast::{Expr, Name};

impl<'t> Checker<'t> {
  pub(crate) fn recover(
    &mut self,
    ty: Type,
    mark: Span,
    body: BodyRef<'t>,
    error_name: Option<&'t Name>,
  ) -> Result<Type> {
    Err(missing("recover"))
  }

  pub(crate) fn convert_error(&mut self, ty: Type, span: Span) -> Result<()> {
    Err(missing("convert_error"))
  }

  pub(crate) fn unwrap_result(&mut self, ty: Type, expected: bool, span: Span) -> Result<()> {
    Err(missing("unwrap_result"))
  }

  pub(crate) fn unwrap_value(&mut self, ty: Type, node: &'t Expr) -> Result<Type> {
    Err(missing("unwrap_value"))
  }
}
