//! A match on values and ranges.

use crate::base::missing;
use crate::state::{Checker, Exits};
use peak_bytecode::program::Type;
use peak_ir::{Comparison, Slot};
use peak_source::Result;
use peak_syntax::ast::{Expr, ValuePattern};
use std::cmp::Ordering;

impl<'t> Checker<'t> {
  pub(crate) fn compare_choice(
    &mut self,
    ty: Type,
    slot: Slot,
    value: &'t Expr,
    operator: Comparison,
  ) -> Result<()> {
    Err(missing("compare_choice"))
  }

  pub(crate) fn test_choice(&mut self, ty: Type, slot: Slot, choice: &'t ValuePattern) -> Result<()> {
    Err(missing("test_choice"))
  }

  pub(crate) fn match_choices(
    &mut self,
    subject: Type,
    node: &'t Expr,
    discarded: bool,
    exits: &mut Exits,
  ) -> Result<Type> {
    Err(missing("match_choices"))
  }
}

pub(crate) fn order_values(a: &Expr, b: &Expr) -> Ordering {
  Ordering::Equal
}

pub(crate) fn covers(wide: &ValuePattern, narrow: &ValuePattern) -> bool {
  false
}
