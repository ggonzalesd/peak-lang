//! Writes the functions that explain a failed assert.

use crate::base::missing;
use crate::state::Checker;
use peak_bytecode::program::Type;
use peak_ir::Slot;
use peak_source::{Result, Span};

impl<'t> Checker<'t> {
  pub(crate) fn build_describe(&mut self, ty: Type, span: Span) -> Result<()> {
    Err(missing("build_describe"))
  }

  pub(crate) fn return_difference(&mut self, ty: Type, name: &str, slot: Slot, span: Span) -> Result<()> {
    Err(missing("return_difference"))
  }

  pub(crate) fn build_differ(&mut self, ty: Type, span: Span) -> Result<()> {
    Err(missing("build_differ"))
  }
}
