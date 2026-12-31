//! Finds types, aliases, interfaces and members by name.

use crate::base::missing;
use crate::state::{Checker, GenericId, InterfaceId};
use peak_bytecode::program::Type;
use peak_source::Result;
use peak_syntax::ast::{Module, Name};

impl<'t> Checker<'t> {
  pub(crate) fn find_alias(&self, name: &str, home: Module) -> Option<usize> {
    None
  }

  pub(crate) fn resolve_alias(&mut self, alias: usize) -> Result<Type> {
    Err(missing("resolve_alias"))
  }

  pub(crate) fn find_generic(&self, name: &str) -> Option<GenericId> {
    None
  }

  pub(crate) fn interface_in(&self, home: Module, name: &str) -> Option<InterfaceId> {
    None
  }

  /// An interface of the prelude with this name.
  pub(crate) fn is_standard(&self, interface: InterfaceId, name: &str) -> bool {
    false
  }

  pub(crate) fn has_output(&self, interface: InterfaceId) -> bool {
    false
  }

  pub(crate) fn find_interface(&self, name: &str) -> Option<InterfaceId> {
    None
  }

  /// `EMPTY` if no struct, enum or alias has the name.
  pub(crate) fn named_type(&mut self, name: &Name) -> Result<Type> {
    Err(missing("named_type"))
  }

  pub(crate) fn inside_impl(&self, owner: Type) -> bool {
    false
  }

  pub(crate) fn find_member(&self, ty: Type, name: &str) -> Option<usize> {
    None
  }

  pub(crate) fn member_index(&self, ty: Type, name: &Name) -> Result<usize> {
    Err(missing("member_index"))
  }
}

pub(crate) fn is_reserved(name: &str) -> bool {
  false
}
