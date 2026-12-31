//! Checks that an impl has what its interface asks for.

use crate::base::missing;
use crate::state::{Checker, ImplId, InterfaceId, Node};
use peak_ir::FunctionId;
use peak_source::Result;

impl<'t> Checker<'t> {
  pub(crate) fn matches_interface(
    &mut self,
    method: FunctionId,
    wanted: FunctionId,
    implementation: ImplId,
  ) -> Result<bool> {
    Err(missing("matches_interface"))
  }

  pub(crate) fn signature(&mut self, wanted: FunctionId, implementation: ImplId) -> Result<String> {
    Err(missing("signature"))
  }

  pub(crate) fn set_contract(
    &mut self,
    method: FunctionId,
    wanted: Node<'t>,
    interface: InterfaceId,
  ) -> Result<()> {
    Err(missing("set_contract"))
  }

  pub(crate) fn check_impl(&mut self, implementation: ImplId) -> Result<()> {
    Err(missing("check_impl"))
  }
}
