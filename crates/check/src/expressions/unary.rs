//! Unary operators and interpolated strings.

use crate::base::missing;
use crate::state::Checker;
use peak_bytecode::program::Type;
use peak_source::{Result, Span};
use peak_syntax::ast::Expr;

impl<'t> Checker<'t> {
  pub(crate) fn reject_parameter(&self, ty: Type, usage: &str, span: Span) -> Result<()> {
    Err(missing("reject_parameter"))
  }

  pub(crate) fn format_number(&mut self, ty: Type, span: Span) {}

  pub(crate) fn interpolation(&mut self, node: &'t Expr) -> Result<Type> {
    Err(missing("interpolation"))
  }

  pub(crate) fn unary(&mut self, node: &'t Expr) -> Result<Type> {
    Err(missing("unary"))
  }
}
