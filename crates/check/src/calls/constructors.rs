//! Builds variants and structs.

use crate::base::missing;
use crate::state::{Chain, Checker};
use peak_bytecode::program::Type;
use peak_source::{Result, Span};
use peak_syntax::ast::Expr;

impl<'t> Checker<'t> {
  pub(crate) fn construct(&mut self, ty: Type, tag: u32, span: Span) -> Type {
    ty
  }

  pub(crate) fn constructor(
    &mut self,
    ty: Type,
    open: bool,
    chain: &mut Chain<'t>,
    after: Span,
  ) -> Result<Type> {
    Err(missing("constructor"))
  }

  /// `Some`, `None`, `Ok` and `Err`.
  pub(crate) fn standard_constructor(&mut self, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    Err(missing("standard_constructor"))
  }

  pub(crate) fn struct_literal(&mut self, ty: Type, open: bool, hint: Type, node: &'t Expr) -> Result<Type> {
    Err(missing("struct_literal"))
  }

  pub(crate) fn anonymous_literal(&mut self, node: &'t Expr) -> Result<Type> {
    Err(missing("anonymous_literal"))
  }
}
