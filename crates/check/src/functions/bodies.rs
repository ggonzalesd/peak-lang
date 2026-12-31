//! Checks the body of every function.

use crate::base::missing;
use crate::state::{Checker, Function};
use peak_ir::FunctionId;
use peak_source::Result;

impl<'t> Checker<'t> {
  pub(crate) fn native_name(&self, function: &Function) -> Result<String> {
    Err(missing("native_name"))
  }

  pub(crate) fn check_native(&self, function: &Function<'t>) -> Result<()> {
    Err(missing("check_native"))
  }

  /// Writes a function that the compiler makes for one type.
  pub(crate) fn build_function(&mut self, function: FunctionId) -> Result<()> {
    Err(missing("build_function"))
  }

  pub(crate) fn check_function(&mut self, function: FunctionId) -> Result<()> {
    Err(missing("check_function"))
  }
}
