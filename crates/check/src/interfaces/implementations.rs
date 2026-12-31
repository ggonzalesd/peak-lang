//! Which types implement which interfaces.

use crate::base::missing;
use crate::state::{Checker, ImplId, InterfaceId};
use peak_bytecode::program::Type;
use peak_source::Result;

/// One of the ways in which a type implements an interface.
#[derive(Clone, Debug)]
pub(crate) struct Found {
  /// Absent in a type parameter or a basic type.
  pub implementation: Option<ImplId>,
  pub arguments: Vec<Type>,
}

impl<'t> Checker<'t> {
  /// Visits them from a position that starts at zero.
  pub(crate) fn next_implementation(
    &mut self,
    ty: Type,
    interface: InterfaceId,
    limited: bool,
    position: &mut usize,
  ) -> Result<Option<Found>> {
    Err(missing("next_implementation"))
  }

  pub(crate) fn find_implementation(
    &mut self,
    ty: Type,
    interface: InterfaceId,
    limited: bool,
  ) -> Result<Option<Vec<Type>>> {
    Err(missing("find_implementation"))
  }

  /// An impl that a program wrote, or a limit of a parameter.
  pub(crate) fn written_implementation(&mut self, ty: Type, name: &str) -> Result<Option<Vec<Type>>> {
    Err(missing("written_implementation"))
  }

  pub(crate) fn is_comparable(&mut self, ty: Type) -> Result<bool> {
    Err(missing("is_comparable"))
  }

  /// What prevents a type from having a hash.
  pub(crate) fn hash_problem(&mut self, ty: Type) -> Result<Option<String>> {
    Err(missing("hash_problem"))
  }

  /// The operators that the language gives to a type.
  pub(crate) fn builtin_arguments(&mut self, ty: Type, interface: InterfaceId) -> Result<Option<Vec<Type>>> {
    Err(missing("builtin_arguments"))
  }
}
