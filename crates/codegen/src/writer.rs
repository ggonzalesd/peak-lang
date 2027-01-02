//! The state of the writer: the code of one body, its source positions and
//! the numbers of the module that every body needs.

use std::collections::HashMap;

use peak_bytecode::program::{Type, types};
use peak_ir::{BoxId, FunctionId, Instruction, Module, ModuleType, Slot, VariableId};
use peak_source::{Diagnostic, Result, Span};

/// Where an instruction starts, by its offset in the body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mark {
  pub offset: usize,
  pub span: Span,
}

/// Numbers that belong to the whole program, not to one body.
pub(crate) struct Context<'m> {
  pub module: &'m Module,
  /// File number of each module type. None for the hidden ones.
  pub type_ids: Vec<Option<Type>>,
  /// Number in the program of each function. None for the skipped ones.
  pub function_ids: Vec<Option<u32>>,
  /// Native calls written so far.
  pub natives: u32,
  /// The first slot of the function being written.
  pub first_slot: Slot,
}

impl<'m> Context<'m> {
  pub fn new(module: &'m Module) -> Self {
    let mut type_ids: Vec<Option<Type>> = Vec::with_capacity(module.types.len());
    let mut types_found = 0;
    // Two function types can differ only in what the program may change, and one
    // is used as the other.
    let mut functions = HashMap::new();
    for ty in &module.types {
      let next = types::FIRST_ENUM + types_found;
      let id = match ty {
        ModuleType::Hidden => None,
        ModuleType::Same(other) => {
          let place = other.checked_sub(types::FIRST_ENUM).map(|place| place as usize);
          place.and_then(|place| type_ids.get(place).copied().flatten())
        }
        ModuleType::Function(members) => Some(*functions.entry(members).or_insert(next)),
        _ => Some(next),
      };
      types_found += Type::from(id == Some(next));
      type_ids.push(id);
    }
    let mut function_ids = Vec::with_capacity(module.functions.len());
    let mut functions_found = 0;
    for function in &module.functions {
      if function.skipped {
        function_ids.push(None);
      } else {
        function_ids.push(Some(functions_found));
        functions_found += 1;
      }
    }
    Self { module, type_ids, function_ids, natives: 0, first_slot: 0 }
  }
}

/// The code of one body with the positions that point into it.
pub(crate) struct Writer<'w, 'm> {
  pub bytes: Vec<u8>,
  pub marks: Vec<Mark>,
  pub ctx: &'w mut Context<'m>,
}

impl<'w, 'm> Writer<'w, 'm> {
  pub fn new(ctx: &'w mut Context<'m>) -> Self {
    Self { bytes: Vec::new(), marks: Vec::new(), ctx }
  }

  /// Writes instructions, adding a mark when the position changes.
  pub fn region(&mut self, region: &[Instruction]) -> Result<()> {
    for instruction in region {
      if self.needs_mark(instruction.span) {
        self.marks.push(Mark { offset: self.bytes.len(), span: instruction.span });
      }
      self.instruction(instruction)?;
    }
    Ok(())
  }

  fn needs_mark(&self, span: Span) -> bool {
    match self.marks.last() {
      None => true,
      Some(last) => {
        last.span.file != span.file || last.span.line != span.line || last.span.column != span.column
      }
    }
  }

  /// Writes a body that goes after a length. Its marks move with it.
  pub fn sized(&mut self, write: impl FnOnce(&mut Writer<'_, 'm>) -> Result<()>) -> Result<()> {
    let (bytes, marks) = {
      let mut child = Writer::new(&mut *self.ctx);
      write(&mut child)?;
      (child.bytes, child.marks)
    };
    check_program_size(bytes.len())?;
    self.number(bytes.len() as u64);
    let start = self.bytes.len();
    self.marks.extend(marks.into_iter().map(|mark| Mark { offset: mark.offset + start, span: mark.span }));
    self.bytes.extend_from_slice(&bytes);
    Ok(())
  }

  pub fn body(&mut self, region: &[Instruction]) -> Result<()> {
    self.sized(|child| child.region(region))
  }

  pub fn byte(&mut self, value: u8) {
    self.bytes.push(value);
  }

  pub fn push_all(&mut self, data: &[u8]) {
    self.bytes.extend_from_slice(data);
  }

  pub fn number(&mut self, value: u64) {
    push_number(&mut self.bytes, value);
  }

  /// Writes a value that must fit in one byte.
  pub fn small(&mut self, value: u32) -> Result<()> {
    self.byte(byte_of(value)?);
    Ok(())
  }

  /// Writes a code and then a slot counted from the first one of the function.
  pub fn slot(&mut self, code: u8, slot: Slot) -> Result<()> {
    let number = self.relative(slot)?;
    self.byte(code);
    self.number(number);
    Ok(())
  }

  /// The slot counted from the first one of the function.
  pub fn relative(&self, slot: Slot) -> Result<u64> {
    let first = self.ctx.first_slot;
    slot
      .checked_sub(first)
      .map(u64::from)
      .ok_or_else(|| invalid("A slot is before the first one of the function"))
  }

  /// The slot plus one, which is how the bytecode writes an optional slot.
  pub fn slot_plus_one(&self, slot: Slot) -> Result<u64> {
    Ok(self.relative(slot)? + 1)
  }

  /// Writes the number of a type, which is its file number.
  pub fn file_type(&mut self, ty: Type) -> Result<()> {
    let number = self.type_number(ty)?;
    self.number(number);
    Ok(())
  }

  pub fn type_number(&self, ty: Type) -> Result<u64> {
    match ty.checked_sub(types::FIRST_ENUM) {
      None => Ok(u64::from(ty)),
      Some(index) => {
        let number = *lookup(&self.ctx.type_ids, index)?;
        number.map(u64::from).ok_or_else(|| invalid("A type is not in the program"))
      }
    }
  }

  /// Its number plus one, or zero.
  pub fn optional_function(&mut self, function: Option<FunctionId>) -> Result<()> {
    let number = match function {
      Some(function) => self.function_number(function)?.saturating_add(1),
      None => 0,
    };
    self.number(number);
    Ok(())
  }

  pub fn function_number(&self, function: FunctionId) -> Result<u64> {
    let number = *lookup(&self.ctx.function_ids, function)?;
    number.map(u64::from).ok_or_else(|| invalid("A call goes to a function that is not in the program"))
  }

  /// The global number of a variable, if a function uses it.
  pub fn global(&self, variable: VariableId) -> Result<Option<u32>> {
    Ok(lookup(&self.ctx.module.variables, variable)?.global)
  }

  /// The type of the record of a box, if its variable is shared.
  pub fn box_record(&self, shared: BoxId) -> Result<Option<Type>> {
    Ok(lookup(&self.ctx.module.boxes, shared)?.record)
  }
}

/// Appends a number in base 128, least significant group first.
pub(crate) fn push_number(out: &mut Vec<u8>, mut value: u64) {
  while value > 127 {
    out.push(((value & 127) | 128) as u8);
    value >>= 7;
  }
  out.push(value as u8);
}

pub(crate) fn byte_of(value: u32) -> Result<u8> {
  u8::try_from(value).map_err(|_| invalid("A number does not fit in a byte"))
}

pub(crate) fn lookup<T>(items: &[T], index: u32) -> Result<&T> {
  items.get(index as usize).ok_or_else(|| invalid("An index is outside its table"))
}

pub(crate) fn check_program_size(length: usize) -> Result<()> {
  if u32::try_from(length).is_err() {
    return Err(Diagnostic::new(Span::default(), "C901", "Program too large"));
  }
  Ok(())
}

/// An error for a module that the checker should not have given us.
pub(crate) fn invalid(message: &'static str) -> Box<Diagnostic> {
  Diagnostic::new(Span::default(), "C910", message)
}

/// The error of an operation that a group does not write.
pub(crate) fn misplaced() -> Box<Diagnostic> {
  invalid("An operation was sent to the wrong group of the code generator")
}
