//! Reading and writing the standard streams, and the blocks that print.

use peak_ir::{Instruction, Op};
use peak_source::Result;

use crate::writer::{Writer, misplaced};

impl Writer<'_, '_> {
  pub(crate) fn output(&mut self, i: &Instruction) -> Result<()> {
    match &i.op {
      Op::ReadLine => self.byte(b'r'),
      Op::Write => self.byte(b'W'),
      Op::WriteError => self.byte(b'E'),
      Op::Prints(body) => {
        self.byte(b'9');
        self.body(body)?;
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

  use crate::support::{at, bytes};

  #[test]
  fn streams_and_printing() -> Result<()> {
    let module = Module::default();
    let read = at(types::TEXT, Op::ReadLine);
    let write = at(types::EMPTY, Op::Write);
    let failed = at(types::EMPTY, Op::WriteError);
    assert_eq!(bytes(&module, vec![read, write, failed])?, b"rWE");
    let print = Op::Prints(vec![at(types::BOOLEAN, Op::Boolean(false))]);
    assert_eq!(bytes(&module, vec![at(types::EMPTY, print)])?, b"9\x01B");
    Ok(())
  }
}
