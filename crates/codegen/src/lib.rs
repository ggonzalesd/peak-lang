//! Bytecode from the typed code of the checker. The bytes are the ones that
//! the C generator writes for the same code.

mod arithmetic;
mod control;
mod instruction;
mod lists;
mod output;
mod positions;
mod testing;
mod text;
mod types;
mod values;
mod variables;
mod writer;

#[cfg(test)]
mod support;

use peak_bytecode::program::Program;
use peak_ir::{Function, Module};
use peak_source::Result;

use writer::{Context, Writer, check_program_size};

/// Writes a whole program: its types, its functions, its globals, then the
/// main block, and the positions after them.
pub fn generate(module: &Module) -> Result<Program> {
  let mut ctx = Context::new(module);
  let mut out = Writer::new(&mut ctx);
  out.module_types()?;
  let functions = module.functions.iter().filter(|function| !function.skipped);
  out.number(functions.clone().count() as u64);
  for function in functions {
    write_function(&mut out, function)?;
  }
  out.ctx.first_slot = 0;
  out.number(module.globals.len() as u64);
  for global in &module.globals {
    out.file_type(*global)?;
  }
  out.region(&module.main)?;
  let Writer { bytes, marks, .. } = out;
  check_program_size(bytes.len())?;
  let positions = positions::encode(&module.files, &marks)?;
  Ok(Program { code: bytes, positions: Some(positions), tests: module.tests.clone() })
}

fn write_function(out: &mut Writer, function: &Function) -> Result<()> {
  out.number(function.parameters.len() as u64);
  for parameter in &function.parameters {
    out.file_type(*parameter)?;
  }
  out.file_type(function.result)?;
  out.ctx.first_slot = function.first_slot;
  out.body(&function.body)
}

#[cfg(test)]
mod tests {
  use peak_bytecode::program::types;
  use peak_ir::{Function, Instruction, Module, Op};
  use peak_source::Result;

  use crate::support::{at, span, write};
  use crate::writer::Mark;

  fn located(line: u32, column: u32, op: Op) -> Instruction {
    Instruction { span: span(0, line, column), ty: types::EMPTY, op }
  }

  #[test]
  fn marks_merge_through_nested_bodies() -> Result<()> {
    let body = vec![located(2, 1, Op::Unit), located(2, 1, Op::Unit), located(3, 4, Op::Drop)];
    let region = vec![located(1, 1, Op::Loop(body)), located(3, 4, Op::Return)];
    let (bytes, marks) = write(&Module::default(), &region)?;
    assert_eq!(bytes, b"P\x03nnDU");
    let expected = vec![
      Mark { offset: 0, span: span(0, 1, 1) },
      Mark { offset: 2, span: span(0, 2, 1) },
      Mark { offset: 4, span: span(0, 3, 4) },
    ];
    assert_eq!(marks, expected);
    Ok(())
  }

  #[test]
  fn sibling_bodies_add_only_real_changes() -> Result<()> {
    // A body starts with no marks, so its first instruction always has one.
    let branch = Op::If { body: vec![located(1, 1, Op::Unit)], otherwise: vec![located(3, 1, Op::Unit)] };
    let (bytes, marks) = write(&Module::default(), &vec![located(1, 1, branch)])?;
    assert_eq!(bytes, b"I\x01n\x01n");
    let expected = vec![
      Mark { offset: 0, span: span(0, 1, 1) },
      Mark { offset: 2, span: span(0, 1, 1) },
      Mark { offset: 4, span: span(0, 3, 1) },
    ];
    assert_eq!(marks, expected);
    Ok(())
  }

  #[test]
  fn a_change_of_file_is_a_change_of_position() -> Result<()> {
    let second = Instruction { span: span(1, 1, 1), ty: types::EMPTY, op: Op::Unit };
    let (_, marks) = write(&Module::default(), &vec![at(types::EMPTY, Op::Unit), second])?;
    let offsets: Vec<usize> = marks.iter().map(|mark| mark.offset).collect();
    assert_eq!(offsets, vec![0, 1]);
    Ok(())
  }

  #[test]
  fn a_program_with_a_function_and_positions() -> Result<()> {
    let function = Function {
      parameters: vec![types::INTEGER],
      result: types::EMPTY,
      body: vec![at(types::EMPTY, Op::Unit)],
      skipped: false,
      first_slot: 1,
    };
    let module = Module {
      functions: vec![function],
      globals: vec![types::INTEGER],
      main: vec![located(2, 1, Op::Drop)],
      files: vec!["a.peak".to_string()],
      ..Module::default()
    };
    let program = crate::generate(&module)?;
    assert_eq!(program.code, b"\x00\x01\x01\x01\x00\x01n\x01\x01D");
    let positions = program.positions.unwrap_or_default();
    assert_eq!(positions, b"\x01\x06a.peak\x06\x00\x01\x01\x03\x00\x02\x01");
    Ok(())
  }
}
