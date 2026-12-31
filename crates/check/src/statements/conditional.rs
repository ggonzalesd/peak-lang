//! If, if let and the branches of tests.

use crate::base::missing;
use crate::state::{Checker, Exits};
use peak_source::Result;
use peak_syntax::ast::Statement;

impl<'t> Checker<'t> {
  /// An `if`, a test or the block of an `assert`.
  pub(crate) fn conditional(&mut self, node: &'t Statement) -> Result<Exits> {
    Err(missing("conditional"))
  }
}
