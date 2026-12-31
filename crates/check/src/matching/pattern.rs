//! Patterns and the variables that they bind.

use crate::base::missing;
use crate::state::{Checker, Variant};
use peak_bytecode::program::Type;
use peak_ir::Slot;
use peak_source::Result;
use peak_syntax::ast::{Expr, Name, Pattern};

/// What `if let` tests. The caller emits the instruction with its branches.
#[derive(Clone, Debug)]
pub(crate) struct PatternTest {
  pub tag: u32,
  pub variant: Variant,
}

impl<'t> Checker<'t> {
  pub(crate) fn bind_payload(&mut self, pattern: &'t Pattern, variant: &Variant) -> Result<Slot> {
    Err(missing("bind_payload"))
  }

  pub(crate) fn unpack_payload(&mut self, pattern: &'t Pattern, variant: &Variant, slot: Slot) -> Result<()> {
    Err(missing("unpack_payload"))
  }

  pub(crate) fn names_type(&self, name: &Name, ty: Type) -> bool {
    false
  }

  pub(crate) fn pattern_test(&mut self, pattern: &'t Pattern, subject: &'t Expr) -> Result<PatternTest> {
    Err(missing("pattern_test"))
  }
}
