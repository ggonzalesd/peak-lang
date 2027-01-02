//! Checks a program before it can run and collects what the machine needs.
//! It simulates the types of the operand stack and of the variables in the
//! order of the instructions.

mod collections;
mod control;
mod data;
mod foreign;
mod generators;
mod region;
mod tables;
mod tasks;
mod values;

use std::collections::{BTreeSet, HashMap};

pub use foreign::{Foreign, Shape};

use crate::program::{FindNative, Native, Program, Type};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeKind {
  Record,
  Enum,
  Option,
  Result,
  /// A method of a struct that can be called later.
  Method {
    function: u32,
    bound: bool,
  },
  List,
  Array {
    length: u32,
  },
  /// What it gives is its member.
  Task,
  /// What it takes and then what it returns are its members.
  Function,
}

impl TypeKind {
  pub fn is_enum(self) -> bool {
    matches!(self, Self::Enum | Self::Option | Self::Result)
  }

  pub fn is_list(self) -> bool {
    matches!(self, Self::List | Self::Array { .. })
  }
}

#[derive(Clone, Debug)]
pub struct TypeInfo {
  pub kind: TypeKind,
  /// Fields, payloads or elements. A method has none.
  pub members: Vec<Type>,
  /// Nothing inside changes, so several threads can read it.
  pub frozen: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Function {
  pub parameters: Vec<Type>,
  /// `types::EMPTY` for the main code.
  pub result: Type,
  pub slots: u32,
  /// Maximum depth of the operand stack.
  pub operands: usize,
  /// Where its body starts and ends in the code.
  pub start: usize,
  pub end: usize,
}

/// A program that passed every check. Only this can run.
#[derive(Debug)]
pub struct Verified {
  program: Program,
  types: Vec<TypeInfo>,
  functions: Vec<Function>,
  globals: Vec<Type>,
  main: Function,
  natives: Vec<&'static Native>,
  local_sites: Vec<bool>,
  foreigns: HashMap<usize, Foreign>,
}

impl Verified {
  pub fn program(&self) -> &Program {
    &self.program
  }

  /// The table of types. The first one has the number `types::FIRST_ENUM`.
  pub fn types(&self) -> &[TypeInfo] {
    &self.types
  }

  /// `None` for a primitive type.
  pub fn type_info(&self, kind: Type) -> Option<&TypeInfo> {
    lookup(&self.types, kind)
  }

  pub fn functions(&self) -> &[Function] {
    &self.functions
  }

  /// Types of the variables that the functions share.
  pub fn globals(&self) -> &[Type] {
    &self.globals
  }

  pub fn main(&self) -> &Function {
    &self.main
  }

  /// The libraries of C that the program uses, each one once.
  pub fn libraries(&self) -> BTreeSet<&str> {
    self.foreigns.values().map(|foreign| foreign.library.as_str()).collect()
  }

  /// The call of C whose instruction starts at this offset.
  pub fn foreign(&self, offset: usize) -> Option<&Foreign> {
    self.foreigns.get(&offset)
  }

  /// Native functions by their index in the code.
  pub fn natives(&self) -> &[&'static Native] {
    &self.natives
  }

  /// True if the record that the instruction at this offset creates is only
  /// read field by field, so it can live outside the heap.
  pub fn is_local_site(&self, offset: usize) -> bool {
    self.local_sites.get(offset) == Some(&true)
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VerifyError {
  /// Offset in the code.
  pub offset: usize,
  pub message: &'static str,
}

fn lookup(types: &[TypeInfo], kind: Type) -> Option<&TypeInfo> {
  let index = kind.checked_sub(crate::program::types::FIRST_ENUM)?;
  types.get(usize::try_from(index).ok()?)
}

pub fn verify(program: Program, natives: FindNative) -> Result<Verified, VerifyError> {
  let mut verifier = region::Verifier::new(&program.code, natives);
  let checked = verifier.program();
  let offset = verifier.offset;
  match checked {
    Ok(main) => {
      let region::Verifier { types, functions, globals, natives, local_sites, foreigns, .. } = verifier;
      Ok(Verified { program, types, functions, globals, main, natives, local_sites, foreigns })
    }
    Err(message) => Err(VerifyError { offset, message }),
  }
}

#[cfg(test)]
mod tests;
