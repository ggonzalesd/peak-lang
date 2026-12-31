//! Methods of text, concatenation and the conversions to and from text.

use peak_ir::{Instruction, Op};
use peak_source::Result;

use crate::writer::{Writer, misplaced};

impl Writer<'_, '_> {
  pub(crate) fn text(&mut self, i: &Instruction) -> Result<()> {
    match &i.op {
      Op::TextMethod(method) => {
        self.byte(b'O');
        self.small(*method)?;
        self.file_type(i.ty)?;
      }
      Op::Concat(count) => {
        self.byte(b'$');
        self.number(u64::from(*count));
      }
      Op::Format(ty) => {
        self.byte(b'e');
        self.small(*ty)?;
      }
      Op::Parse => {
        self.byte(b'p');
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
  use peak_ir::{Module, Op};
  use peak_source::Result;

  use crate::support::{at, bytes, with_struct};

  #[test]
  fn text_operations() -> Result<()> {
    let module = with_struct();
    let method = at(types::INTEGER, Op::TextMethod(2));
    let concat = at(types::TEXT, Op::Concat(3));
    let format = at(types::TEXT, Op::Format(types::INTEGER));
    let parse = at(types::FIRST_ENUM, Op::Parse);
    assert_eq!(bytes(&module, vec![method, concat, format, parse])?, b"O\x02\x01$\x03e\x01p\x20");
    Ok(())
  }

  #[test]
  fn an_empty_module_has_no_text_to_write() -> Result<()> {
    assert_eq!(bytes(&Module::default(), Vec::new())?, b"");
    Ok(())
  }
}
