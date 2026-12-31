//! How a program writes a type, for messages.

use crate::state::{Checker, InterfaceId};
use peak_bytecode::program::Type;

impl<'t> Checker<'t> {
  pub(crate) fn join_types(&self, name: &str, arguments: &[Type], open: &str, close: &str) -> String {
    String::new()
  }

  pub(crate) fn type_text(&self, ty: Type) -> String {
    String::new()
  }

  pub(crate) fn bound_text(&self, interface: InterfaceId, arguments: &[Type]) -> String {
    String::new()
  }
}
