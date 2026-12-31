//! Declares the structs, enums, aliases and interfaces of every file.

use crate::base::missing;
use crate::state::{Checker, Definition};
use peak_bytecode::program::Type;
use peak_source::Result;
use peak_syntax::ast::{Item, Name, TypeItem};

impl<'t> Checker<'t> {
  pub(crate) fn reserve_name(&mut self, name: &Name) -> Result<()> {
    Err(missing("reserve_name"))
  }

  pub(crate) fn declare_members(&self, item: &'t TypeItem) -> Result<Definition> {
    Err(missing("declare_members"))
  }

  pub(crate) fn declare_type(&mut self, item: &'t Item) -> Result<()> {
    Err(missing("declare_type"))
  }

  pub(crate) fn define_type(&mut self, item: &'t TypeItem, this: Type) -> Result<()> {
    Err(missing("define_type"))
  }

  /// The version with unknown types of a generic one.
  pub(crate) fn declared_type(&mut self, item: &'t TypeItem) -> Result<Type> {
    Err(missing("declared_type"))
  }

  pub(crate) fn define_types(&mut self) -> Result<()> {
    Err(missing("define_types"))
  }
}
