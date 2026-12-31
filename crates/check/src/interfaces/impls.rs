//! Declares the impls.

use crate::base::missing;
use crate::state::{Bound, Checker, Implementation};
use peak_bytecode::program::Type;
use peak_source::{Result, Span};
use peak_syntax::ast::Script;

impl<'t> Checker<'t> {
  pub(crate) fn has_own_argument(&self, bound: &Bound) -> bool {
    false
  }

  pub(crate) fn impl_output(&mut self, script: &'t Script, position: usize, name: &str) -> Result<Type> {
    Err(missing("impl_output"))
  }

  pub(crate) fn declare_family(&mut self, family: usize, is_list: bool, span: Span) -> Result<()> {
    Err(missing("declare_family"))
  }

  pub(crate) fn declare_impl(&mut self, script: &'t Script, position: usize) -> Result<Implementation<'t>> {
    Err(missing("declare_impl"))
  }

  pub(crate) fn declare_impls(&mut self) -> Result<()> {
    Err(missing("declare_impls"))
  }
}
