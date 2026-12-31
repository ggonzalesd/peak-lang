//! Declares the signatures of the functions.

use crate::base::missing;
use crate::state::{Checker, Node, Scope};
use peak_bytecode::program::Type;
use peak_ir::FunctionId;
use peak_source::Result;
use peak_syntax::ast::Script;

impl<'t> Checker<'t> {
  pub(crate) fn declare_function(
    &mut self,
    node: Node<'t>,
    owner: Type,
    position: usize,
    scope: Scope,
    origin: Option<FunctionId>,
  ) -> Result<()> {
    Err(missing("declare_function"))
  }

  pub(crate) fn declare_method(
    &mut self,
    node: Node<'t>,
    owner: Type,
    position: usize,
    outer: &Scope,
  ) -> Result<()> {
    Err(missing("declare_method"))
  }

  pub(crate) fn declare_defaults(&mut self, function: FunctionId) -> Result<()> {
    Err(missing("declare_defaults"))
  }

  pub(crate) fn declare_functions(&mut self, script: &'t Script) -> Result<()> {
    Err(missing("declare_functions"))
  }
}
