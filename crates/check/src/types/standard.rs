//! Types that are built from other types, and the ones that every program has.

use crate::base::missing;
use crate::state::{Checker, Definition, Kind, Variant};
use peak_bytecode::program::{Type, types};
use peak_source::{Result, Span};
use peak_syntax::ast::{Name, Text};

/// The standard types, in the order in which `standard_types` registers them.
pub(crate) const LINE_OPTION: Type = types::FIRST_ENUM;
pub(crate) const IO_ERROR: Type = types::FIRST_ENUM + 1;
pub(crate) const LINE_RESULT: Type = types::FIRST_ENUM + 2;
pub(crate) const WRITE_RESULT: Type = types::FIRST_ENUM + 3;
pub(crate) const CAST_ERROR: Type = types::FIRST_ENUM + 4;
pub(crate) const PARSE_ERROR: Type = types::FIRST_ENUM + 5;
pub(crate) const INDEX_ERROR: Type = types::FIRST_ENUM + 6;

impl<'t> Checker<'t> {
  pub(crate) fn register_type(&mut self, value: Definition) -> Type {
    types::EMPTY
  }

  /// An `Option` or a `Result`.
  pub(crate) fn standard_enum(
    &mut self,
    kind: Kind,
    success: Type,
    failure: Type,
    span: Span,
  ) -> Result<Type> {
    Err(missing("standard_enum"))
  }

  /// A length of zero makes a list.
  pub(crate) fn list_type(&mut self, element: Type, length: u32) -> Type {
    types::EMPTY
  }

  pub(crate) fn standard_types(&mut self) -> Result<()> {
    Err(missing("standard_types"))
  }

  /// A new type parameter.
  pub(crate) fn opaque_type(&mut self, name: Text) -> Type {
    types::EMPTY
  }

  pub(crate) fn tuple_type(&mut self, parts: &[Type]) -> Type {
    types::EMPTY
  }

  /// The parts are what it takes and then what it returns.
  pub(crate) fn function_type(&mut self, parts: &[Type]) -> Type {
    types::EMPTY
  }

  /// An anonymous record.
  pub(crate) fn intern_shape(&mut self, fields: &[Variant]) -> Type {
    types::EMPTY
  }

  pub(crate) fn intern_view(&mut self, owner: Type, frozen: &[bool], tracking: bool) -> Type {
    types::EMPTY
  }
}

/// Keeps the fields sorted by name and remembers their place in the source.
pub(crate) fn insert_field(fields: &mut Vec<Variant>, order: &mut Vec<u32>, name: &Name) -> Result<()> {
  Err(missing("insert_field"))
}
