//! Names that come from other files.

use crate::base::missing;
use crate::state::{Checker, Import};
use peak_source::Result;
use peak_syntax::ast::{Name, Script};

impl<'t> Checker<'t> {
  pub(crate) fn find_import(&self, name: &str) -> Option<Import> {
    None
  }

  pub(crate) fn reject_imported(&self, name: &Name) -> Result<()> {
    Err(missing("reject_imported"))
  }

  pub(crate) fn import_names(&mut self, script: &'t Script, item: usize) -> Result<()> {
    Err(missing("import_names"))
  }
}

pub(crate) fn builtin_module(name: &str) -> Option<&'static str> {
  None
}

pub(crate) fn check_builtin(path: &str, name: &Name) -> Result<()> {
  Err(missing("check_builtin"))
}

pub(crate) fn is_exported_twice(script: &Script, item: usize, index: usize) -> bool {
  false
}
