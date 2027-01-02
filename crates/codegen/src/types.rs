//! The table of types of the program. Hidden types are left out.

use peak_bytecode::program::types;
use peak_ir::ModuleType;
use peak_source::Result;

use crate::writer::Writer;

impl Writer<'_, '_> {
  pub(crate) fn module_types(&mut self) -> Result<()> {
    let module = self.ctx.module;
    let mut next = types::FIRST_ENUM;
    let mut written = Vec::new();
    for (ty, id) in module.types.iter().zip(&self.ctx.type_ids) {
      // A lower number is the one of a type that is already there.
      if *id == Some(next) {
        written.push(ty);
        next += 1;
      }
    }
    self.number(written.len() as u64);
    for ty in written {
      match ty {
        ModuleType::Hidden | ModuleType::Same(_) => {}
        ModuleType::Struct(members) => self.type_members(b'R', members)?,
        ModuleType::Frozen(members) => self.type_members(b'r', members)?,
        ModuleType::Enum(members) => self.type_members(b'Q', members)?,
        ModuleType::Option(members) => self.type_members(b'q', members)?,
        ModuleType::Result(members) => self.type_members(b'd', members)?,
        ModuleType::Function(members) => self.type_members(b'c', members)?,
        ModuleType::List(element) => {
          self.byte(b'l');
          self.number(1);
          self.file_type(*element)?;
        }
        ModuleType::Task(result) => self.type_members(b't', &[*result])?,
        ModuleType::Array { element, length } => {
          self.byte(b'a');
          self.number(1);
          self.file_type(*element)?;
          self.number(u64::from(*length));
        }
        ModuleType::Method { function, bound } => {
          self.byte(b'M');
          let number = self.function_number(*function)?;
          self.number(number);
          self.byte(u8::from(*bound));
        }
      }
    }
    Ok(())
  }

  fn type_members(&mut self, kind: u8, members: &[peak_bytecode::program::Type]) -> Result<()> {
    self.byte(kind);
    self.number(members.len() as u64);
    for member in members {
      self.file_type(*member)?;
    }
    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use peak_bytecode::program::types;
  use peak_ir::{Function, Module, ModuleType};
  use peak_source::Result;

  use crate::writer::{Context, Writer};

  fn table(module: &Module) -> Result<Vec<u8>> {
    let mut ctx = Context::new(module);
    let mut writer = Writer::new(&mut ctx);
    writer.module_types()?;
    Ok(writer.bytes)
  }

  #[test]
  fn hidden_types_are_left_out_and_the_rest_are_numbered() -> Result<()> {
    let module = Module {
      types: vec![ModuleType::Hidden, ModuleType::Struct(Vec::new()), ModuleType::Enum(vec![types::INTEGER])],
      ..Module::default()
    };
    assert_eq!(table(&module)?, b"\x02R\x00Q\x01\x01");
    // The enum is the second type that is written, so its file number is 33.
    let reference = Writer::new(&mut Context::new(&module)).type_number(types::FIRST_ENUM + 2)?;
    assert_eq!(reference, 33);
    Ok(())
  }

  #[test]
  fn methods_lists_and_arrays() -> Result<()> {
    let function = Function {
      parameters: Vec::new(),
      result: types::EMPTY,
      body: Vec::new(),
      skipped: false,
      first_slot: 0,
    };
    let module = Module {
      types: vec![
        ModuleType::Method { function: 0, bound: true },
        ModuleType::List(types::INTEGER),
        ModuleType::Array { element: types::INTEGER, length: 3 },
      ],
      functions: vec![function],
      ..Module::default()
    };
    assert_eq!(table(&module)?, b"\x03M\x00\x01l\x01\x01a\x01\x01\x03");
    Ok(())
  }
}
