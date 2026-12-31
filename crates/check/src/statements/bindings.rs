//! Let, transfers and the variables that they define.

use crate::base::missing;
use crate::state::{Checker, GroupId};
use peak_bytecode::program::Type;
use peak_source::{Result, Span};
use peak_syntax::ast::{Let, Name, Transfer};

/// The statement that defines a variable.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Defining {
  pub constant: bool,
  pub exported: bool,
  /// A `for` over the items of a value.
  pub each: bool,
}

impl<'t> Checker<'t> {
  /// A value or `move name`, and the group of the record that it gives.
  pub(crate) fn transfer(&mut self, value: &'t Transfer, expected: Type) -> Result<(Type, GroupId)> {
    Err(missing("transfer"))
  }

  /// Stores the top of the stack in a new variable.
  pub(crate) fn define(&mut self, defining: Defining, name: &Name, ty: Type, group: GroupId) -> Result<()> {
    Err(missing("define"))
  }

  /// Defines the variables that receive the values of a tuple.
  pub(crate) fn unpack(
    &mut self,
    defining: Defining,
    names: &'t [Name],
    start: Span,
    end: Span,
    ty: Type,
  ) -> Result<()> {
    Err(missing("unpack"))
  }

  pub(crate) fn declaration(&mut self, declared: &'t Let, start: Span) -> Result<()> {
    Err(missing("declaration"))
  }
}

pub(crate) fn value_end(value: &Transfer) -> Span {
  Span::default()
}
