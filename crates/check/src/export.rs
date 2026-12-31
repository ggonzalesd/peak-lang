//! Copies the tables to the typed module.

use crate::state::Checker;
use peak_ir::{Function as IrFunction, ModuleType};

impl<'t> Checker<'t> {
  pub(crate) fn export_types(&self) -> Vec<ModuleType> {
    Vec::new()
  }

  pub(crate) fn export_functions(&mut self) -> Vec<IrFunction> {
    Vec::new()
  }
}
