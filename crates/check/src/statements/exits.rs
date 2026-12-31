//! Return and fail.

use crate::base::missing;
use crate::state::{Checker, Exits};
use peak_source::Result;
use peak_syntax::ast::Statement;

impl<'t> Checker<'t> {
  pub(crate) fn function_exit(&mut self, node: &'t Statement) -> Result<Exits> {
    Err(missing("function_exit"))
  }
}
