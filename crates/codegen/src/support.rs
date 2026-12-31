//! Helpers for the unit tests of the groups.

use peak_bytecode::program::{Type, types};
use peak_ir::{Function, Instruction, Module, ModuleType, Op, Region};
use peak_source::{Result, Span};

use crate::writer::{Context, Mark, Writer};

/// An instruction at line 1, column 1 of file 0.
pub(crate) fn at(ty: Type, op: Op) -> Instruction {
  Instruction { span: span(0, 1, 1), ty, op }
}

pub(crate) fn span(file: u32, line: u32, column: u32) -> Span {
  Span { file, line, column, offset: 0, length: 0 }
}

/// The bytes and the marks of a region written with the module.
pub(crate) fn write(module: &Module, region: &Region) -> Result<(Vec<u8>, Vec<Mark>)> {
  let mut ctx = Context::new(module);
  let mut writer = Writer::new(&mut ctx);
  writer.region(region)?;
  Ok((writer.bytes, writer.marks))
}

/// The bytes of a region written with the module.
pub(crate) fn bytes(module: &Module, region: Region) -> Result<Vec<u8>> {
  Ok(write(module, &region)?.0)
}

/// A module with one struct, which is the type 32 in the file.
pub(crate) fn with_struct() -> Module {
  Module { types: vec![ModuleType::Struct(Vec::new())], ..Module::default() }
}

pub(crate) fn function(skipped: bool) -> Function {
  Function { parameters: Vec::new(), result: types::EMPTY, body: Vec::new(), skipped, first_slot: 0 }
}
