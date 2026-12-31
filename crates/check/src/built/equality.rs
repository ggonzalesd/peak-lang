//! Writes the functions that compare and hash the parts of a type.

use crate::base::missing;
use crate::state::Checker;
use peak_bytecode::program::Type;
use peak_source::{Result, Span};

impl<'t> Checker<'t> {
  pub(crate) fn build_equal(&mut self, ty: Type, span: Span) -> Result<()> {
    Err(missing("build_equal"))
  }

  pub(crate) fn build_hash(&mut self, ty: Type, span: Span) -> Result<()> {
    Err(missing("build_hash"))
  }
}
