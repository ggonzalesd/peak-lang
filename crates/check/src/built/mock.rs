//! Writes the methods of a mock.

use crate::base::missing;
use crate::state::Checker;
use peak_ir::FunctionId;
use peak_source::Result;

impl<'t> Checker<'t> {
  pub(crate) fn build_mock(&mut self, function: FunctionId) -> Result<()> {
    Err(missing("build_mock"))
  }
}
