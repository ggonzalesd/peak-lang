//! The lines that explain a failed assert.

use crate::base::missing;
use crate::state::Checker;
use peak_bytecode::program::Type;
use peak_ir::{Region, Slot};
use peak_source::{Result, Span};
use peak_syntax::ast::Expr;

/// Joins the lines that explain a failure.
#[derive(Debug, Default)]
pub(crate) struct Detail {
  /// Texts to join.
  pub count: u32,
  /// Values shown, up to eight.
  pub values: usize,
  pub names: [Option<String>; 8],
}

impl<'t> Checker<'t> {
  /// False if the value has no text.
  pub(crate) fn show_value(
    &mut self,
    detail: &mut Detail,
    label: &str,
    ty: Type,
    slot: Slot,
    value: Option<&'t Expr>,
    span: Span,
  ) -> Result<bool> {
    Err(missing("show_value"))
  }

  /// The text of a variable or of its fields.
  pub(crate) fn path_text(&self, node: &'t Expr) -> Option<String> {
    None
  }

  pub(crate) fn show_variables(&mut self, detail: &mut Detail, node: &'t Expr) -> Result<()> {
    Err(missing("show_variables"))
  }

  /// Starts the code for a false condition and returns the outer region.
  pub(crate) fn begin_failure(&mut self, message: Option<&'t Expr>, span: Span) -> Result<Region> {
    Err(missing("begin_failure"))
  }

  pub(crate) fn end_failure(&mut self, detail: &Detail, outer: Region, span: Span) {}

  pub(crate) fn show_calls(&mut self, detail: &mut Detail, node: &'t Expr) -> Result<()> {
    Err(missing("show_calls"))
  }
}
