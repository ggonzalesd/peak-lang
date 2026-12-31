//! Compares, hashes and describes a value with the function that fits its type.

use crate::base::missing;
use crate::state::{Build, Checker};
use peak_bytecode::program::Type;
use peak_source::{Result, Span};

impl<'t> Checker<'t> {
  /// The body of the function is written after checking the program.
  pub(crate) fn call_built(&mut self, build: Build, ty: Type, span: Span) -> Result<()> {
    Err(missing("call_built"))
  }

  pub(crate) fn equal_values(&mut self, ty: Type, span: Span) -> Result<()> {
    Err(missing("equal_values"))
  }

  pub(crate) fn hash_value(&mut self, ty: Type, span: Span) -> Result<()> {
    Err(missing("hash_value"))
  }

  /// False if the type has no `Display`.
  pub(crate) fn display_value(&mut self, ty: Type, span: Span) -> Result<bool> {
    Err(missing("display_value"))
  }

  pub(crate) fn describe_value(&mut self, ty: Type, span: Span) -> Result<()> {
    Err(missing("describe_value"))
  }

  pub(crate) fn differ_values(&mut self, ty: Type, span: Span) -> Result<()> {
    Err(missing("differ_values"))
  }
}
