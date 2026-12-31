//! Lists, arrays, indexes and the methods of lists.

use peak_ir::{Instruction, Op};
use peak_source::Result;

use crate::writer::{Writer, misplaced};

impl Writer<'_, '_> {
  pub(crate) fn list(&mut self, i: &Instruction) -> Result<()> {
    match &i.op {
      Op::List { count } => {
        self.byte(b'#');
        self.file_type(i.ty)?;
        self.number(u64::from(*count));
      }
      Op::Fill => {
        self.byte(b'"');
        self.file_type(i.ty)?;
      }
      Op::Index => {
        self.byte(b'(');
        self.file_type(i.ty)?;
      }
      Op::IndexArray => self.byte(b')'),
      Op::IndexKeep => self.byte(b'\\'),
      Op::SetIndex => self.byte(b';'),
      Op::ListMethod { method, list } => {
        self.byte(b'@');
        self.small(*method)?;
        self.file_type(*list)?;
        self.file_type(i.ty)?;
      }
      _ => return Err(misplaced()),
    }
    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use peak_bytecode::program::types;
  use peak_ir::Op;
  use peak_source::Result;

  use crate::support::{at, bytes, with_struct};

  #[test]
  fn list_operations() -> Result<()> {
    let module = with_struct();
    let list = at(types::FIRST_ENUM, Op::List { count: 2 });
    let fill = at(types::INTEGER, Op::Fill);
    let index = at(types::INTEGER, Op::Index);
    let rest = [Op::IndexArray, Op::IndexKeep, Op::SetIndex].map(|op| at(types::EMPTY, op));
    let mut instructions = vec![list, fill, index];
    instructions.extend(rest);
    assert_eq!(bytes(&module, instructions)?, b"#\x20\x02\"\x01(\x01)\\;");
    Ok(())
  }

  #[test]
  fn list_methods_name_the_list_and_the_result() -> Result<()> {
    let module = with_struct();
    let method = at(types::INTEGER, Op::ListMethod { method: 3, list: types::FIRST_ENUM });
    assert_eq!(bytes(&module, vec![method])?, b"@\x03\x20\x01");
    Ok(())
  }
}
