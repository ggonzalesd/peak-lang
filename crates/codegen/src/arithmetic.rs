//! Operators, comparisons and the conversions between numbers.

use peak_bytecode::program::{Type, types};
use peak_ir::{Arithmetic, Comparison, Instruction, Op};
use peak_source::Result;

use crate::writer::{Writer, misplaced};

/// The types that are numbers: integers, floats and decimals, but not char or bool.
fn is_number(ty: Type) -> bool {
  matches!(ty, types::INTEGER | types::I8..=types::F64 | types::DECIMAL)
}

fn arithmetic_code(op: Arithmetic) -> u8 {
  match op {
    Arithmetic::Add => b'+',
    Arithmetic::Subtract => b'-',
    Arithmetic::Multiply => b'*',
    Arithmetic::Divide => b'/',
    Arithmetic::Remainder => b'%',
    Arithmetic::BitAnd => b'&',
    Arithmetic::BitOr => b'|',
    Arithmetic::BitXor => b'^',
    Arithmetic::ShiftLeft => b'{',
    Arithmetic::ShiftRight => b'}',
  }
}

fn comparison_code(op: Comparison) -> u8 {
  match op {
    Comparison::Equal => b'=',
    Comparison::Different => b'~',
    Comparison::Less => b'<',
    Comparison::LessEqual => b'[',
    Comparison::Greater => b'>',
    Comparison::GreaterEqual => b']',
  }
}

impl Writer<'_, '_> {
  pub(crate) fn arithmetic(&mut self, i: &Instruction) -> Result<()> {
    match &i.op {
      Op::Arithmetic(op) => {
        self.operator_prefix(types::EMPTY, i.ty)?;
        self.byte(arithmetic_code(*op));
      }
      Op::Compare { operator, operand } => {
        self.operator_prefix(*operand, i.ty)?;
        self.byte(comparison_code(*operator));
      }
      Op::Negate => {
        self.operator_prefix(types::EMPTY, i.ty)?;
        self.byte(b'_');
      }
      Op::BitNot => {
        self.operator_prefix(types::EMPTY, i.ty)?;
        self.byte(b'`');
      }
      Op::Not => {
        self.operator_prefix(types::EMPTY, i.ty)?;
        self.byte(b'!');
      }
      Op::Convert { from } => self.conversion(b'v', *from, i.ty)?,
      Op::ConvertChecked { from } => self.conversion(b'Y', *from, i.ty)?,
      Op::Wrap { from } => self.conversion(b'y', *from, i.ty)?,
      Op::Hash(ty) => {
        self.byte(b'q');
        self.small(*ty)?;
      }
      _ => return Err(misplaced()),
    }
    Ok(())
  }

  /// Operators on integers use plain instructions. Other numbers name their
  /// type first. The operand is the type of a comparison, else the result.
  fn operator_prefix(&mut self, operand: Type, ty: Type) -> Result<()> {
    let number = if operand == types::EMPTY { ty } else { operand };
    if number != types::INTEGER && is_number(number) {
      self.byte(b'x');
      self.small(number)?;
    }
    Ok(())
  }

  fn conversion(&mut self, code: u8, from: Type, ty: Type) -> Result<()> {
    self.byte(code);
    self.small(from)?;
    self.file_type(ty)
  }
}

#[cfg(test)]
mod tests {
  use peak_bytecode::program::types;
  use peak_ir::{Arithmetic, Comparison, Module, Op};
  use peak_source::Result;

  use crate::support::{at, bytes};

  #[test]
  fn integers_use_plain_operators() -> Result<()> {
    let module = Module::default();
    let add = at(types::INTEGER, Op::Arithmetic(Arithmetic::Add));
    let negate = at(types::INTEGER, Op::Negate);
    let not = at(types::BOOLEAN, Op::Not);
    assert_eq!(bytes(&module, vec![add, negate, not])?, b"+_!");
    Ok(())
  }

  #[test]
  fn other_numbers_name_their_type() -> Result<()> {
    let module = Module::default();
    let add = at(types::F64, Op::Arithmetic(Arithmetic::Add));
    let shift = at(types::U8, Op::Arithmetic(Arithmetic::ShiftRight));
    let negate = at(types::I16, Op::Negate);
    assert_eq!(bytes(&module, vec![add, shift, negate])?, b"x\x0c+x\x07}x\x05_");
    Ok(())
  }

  #[test]
  fn comparisons_use_the_operand_type() -> Result<()> {
    let module = Module::default();
    let number = |operator, operand| at(types::BOOLEAN, Op::Compare { operator, operand });
    let less = number(Comparison::Less, types::I8);
    let text = number(Comparison::Equal, types::TEXT);
    let char_order = number(Comparison::GreaterEqual, types::CHAR);
    assert_eq!(bytes(&module, vec![less, text, char_order])?, b"x\x04<=\x5d");
    Ok(())
  }

  #[test]
  fn chars_and_bools_are_not_numbers() -> Result<()> {
    let module = Module::default();
    let bit_not = at(types::INTEGER, Op::BitNot);
    let bitwise = at(types::BOOLEAN, Op::Arithmetic(Arithmetic::BitAnd));
    assert_eq!(bytes(&module, vec![bit_not, bitwise])?, b"`&");
    Ok(())
  }

  #[test]
  fn conversions_write_the_source_type_then_the_result() -> Result<()> {
    let module = Module::default();
    let convert = at(types::F64, Op::Convert { from: types::INTEGER });
    let checked = at(types::INTEGER, Op::ConvertChecked { from: types::F32 });
    let wrap = at(types::I16, Op::Wrap { from: types::I8 });
    let hash = at(types::INTEGER, Op::Hash(types::TEXT));
    assert_eq!(bytes(&module, vec![convert, checked, wrap, hash])?, b"v\x01\x0cY\x0b\x01y\x04\x05q\x02");
    Ok(())
  }
}
