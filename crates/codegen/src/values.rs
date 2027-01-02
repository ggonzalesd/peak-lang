//! Literals and the operations that take no operand, plus the calls.

use peak_bytecode::program::{PAYLOAD, Type, types};
use peak_ir::{ForeignCall, Instruction, Op};
use peak_source::Result;

use crate::writer::{Writer, invalid, misplaced};

impl Writer<'_, '_> {
  pub(crate) fn constant(&mut self, i: &Instruction) -> Result<()> {
    match &i.op {
      Op::Integer { number, .. } => self.integer(i.ty, *number)?,
      Op::Decimal(text) => {
        self.byte(b'R');
        self.small(types::DECIMAL)?;
        self.push_all(text.as_bytes());
        self.byte(0);
      }
      Op::Real { value, .. } => {
        self.byte(b'R');
        self.small(i.ty)?;
        self.push_all(&value.to_le_bytes());
      }
      Op::Text(text) => {
        self.byte(b'S');
        self.push_all(text.as_bytes());
        self.byte(0);
      }
      Op::Boolean(value) => self.byte(if *value { b'T' } else { b'B' }),
      Op::Unit => self.byte(b'n'),
      Op::Drop => self.byte(b'D'),
      Op::Duplicate => self.byte(b'2'),
      _ => return Err(misplaced()),
    }
    Ok(())
  }

  /// An integer is zigzag coded, so that small negative numbers stay short.
  fn integer(&mut self, ty: Type, number: i64) -> Result<()> {
    if ty == types::INTEGER {
      self.byte(b'N');
    } else {
      self.byte(b'i');
      self.small(ty)?;
    }
    let zigzag = if number < 0 { !(number.cast_unsigned() << 1) } else { number.cast_unsigned() << 1 };
    self.number(zigzag);
    Ok(())
  }

  fn generator(&mut self, i: &Instruction) -> Result<()> {
    match &i.op {
      Op::Generate { waits, output } => self.push_all(match (output, waits) {
        (false, false) => b",\x09",
        (false, true) => b",\x0a",
        (true, false) => b",\x10",
        (true, true) => b",\x11",
      }),
      Op::Output => self.push_all(b",\x12"),
      Op::Outcome => {
        self.push_all(b",\x13");
        self.file_type(i.ty)?;
      }
      Op::Yield => self.push_all(b",\x0b"),
      Op::Resume => self.push_all(b",\x0c"),
      Op::Retire => self.push_all(b",\x0d"),
      Op::Advance { closes } => self.push_all(if *closes { b",\x0f" } else { b",\x0e" }),
      _ => return Err(misplaced()),
    }
    Ok(())
  }

  fn foreign_call(&mut self, call: &ForeignCall, given: Type) -> Result<()> {
    self.push_all(b",\x1a");
    for name in [&call.library, &call.symbol] {
      self.number(name.len() as u64);
      self.push_all(name.as_bytes());
    }
    self.number(call.parameters.len() as u64);
    for parameter in &call.parameters {
      self.file_type(parameter.unwrap_or(types::EMPTY))?;
    }
    let flags = [call.returns, call.is_async, call.is_parallel];
    self.number((0..).zip(flags).map(|(bit, flag)| u64::from(flag) << bit).sum());
    self.number(call.held.into());
    self.file_type(given)?;
    Ok(())
  }

  pub(crate) fn call(&mut self, i: &Instruction) -> Result<()> {
    match &i.op {
      Op::Call(function) => {
        self.byte(b'C');
        let number = self.function_number(*function)?;
        self.number(number);
      }
      Op::CallReference { arguments } => {
        self.byte(b'k');
        self.number(u64::from(*arguments));
      }
      Op::Method => {
        self.byte(b'M');
        self.file_type(i.ty)?;
      }
      Op::Closure(function) => {
        self.byte(b'z');
        self.file_type(i.ty)?;
        let number = self.function_number(*function)?;
        self.number(number);
      }
      Op::Native(name) => {
        self.byte(b'0');
        let index = self.ctx.natives;
        self.ctx.natives = index.checked_add(1).ok_or_else(|| invalid("Too many native calls"))?;
        self.number(u64::from(index));
        self.number(name.len() as u64);
        self.push_all(name.as_bytes());
      }
      Op::Foreign(call) => self.foreign_call(call, i.ty)?,
      Op::Arrange { order } => {
        self.byte(b'd');
        self.number(order.len() as u64);
        for index in order {
          self.number(u64::from(*index));
        }
      }
      Op::Return => self.byte(b'U'),
      Op::Begin { unheard } => {
        self.byte(b'b');
        self.optional_function(*unheard)?;
      }
      Op::Await => self.byte(b'l'),
      Op::Own => self.push_all(b",\0"),
      Op::Hold => self.push_all(b",\x01"),
      Op::AwaitOpen => {
        self.push_all(b",\x02");
        self.file_type(i.ty)?;
      }
      Op::Leave => self.push_all(b",\x03"),
      Op::Pending => {
        self.push_all(b",\x04");
        self.file_type(i.ty)?;
      }
      Op::Settle { unheard } => {
        self.push_all(b",\x05");
        self.optional_function(*unheard)?;
      }
      Op::Cancel => {
        self.byte(b'\'');
        self.file_type(i.ty)?;
      }
      Op::Pause => self.byte(b'Q'),
      Op::Now => self.push_all(b",\x19"),
      Op::Host { waits } => self.push_all(if *waits { b",\x07" } else { b",\x06" }),
      Op::Finish => self.push_all(b",\x08"),
      Op::Generate { .. }
      | Op::Output
      | Op::Outcome
      | Op::Yield
      | Op::Resume
      | Op::Retire
      | Op::Advance { .. } => self.generator(i)?,
      _ => return Err(misplaced()),
    }
    Ok(())
  }

  pub(crate) fn parallel(&mut self, i: &Instruction) -> Result<()> {
    match &i.op {
      Op::Launch(function) => {
        self.push_all(b",\x14");
        self.file_type(i.ty)?;
        let number = self.function_number(*function)?;
        self.number(number);
      }
      Op::Freeze => self.push_all(b",\x15"),
      Op::Copy { thaws } => self.push_all(if *thaws { b",\x1c" } else { b",\x1b" }),
      Op::Guard(opens) => self.push_all(if *opens { b",\x16" } else { b",\x17" }),
      Op::Cell(step) => {
        self.push_all(b",\x18");
        self.number(*step as u64);
        self.file_type(i.ty)?;
      }
      _ => return Err(misplaced()),
    }
    Ok(())
  }

  pub(crate) fn record(&mut self, i: &Instruction) -> Result<()> {
    match &i.op {
      Op::Struct { order } => {
        self.byte(b'F');
        self.file_type(i.ty)?;
        for index in order {
          self.number(u64::from(*index));
        }
      }
      Op::Field(index) => {
        self.byte(b'f');
        self.number(u64::from(*index));
      }
      Op::Payload(tag) => {
        self.byte(PAYLOAD);
        self.number(u64::from(*tag));
      }
      Op::SetField(index) => {
        self.byte(b'w');
        self.number(u64::from(*index));
      }
      Op::Variant(index) => {
        self.byte(b'Z');
        self.file_type(i.ty)?;
        self.number(u64::from(*index));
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

  use crate::support::{at, bytes, function, with_struct};

  #[test]
  fn integers_are_zigzag_coded() -> Result<()> {
    let module = Module::default();
    let int = |number| at(types::INTEGER, Op::Integer { number, large: None });
    assert_eq!(bytes(&module, vec![int(0)])?, b"N\x00");
    assert_eq!(bytes(&module, vec![int(-1)])?, b"N\x01");
    assert_eq!(bytes(&module, vec![int(1)])?, b"N\x02");
    assert_eq!(bytes(&module, vec![int(64)])?, b"N\x80\x01");
    assert_eq!(bytes(&module, vec![int(-65)])?, b"N\x81\x01");
    Ok(())
  }

  #[test]
  fn other_integer_types_name_their_type() -> Result<()> {
    let module = Module::default();
    let number = at(types::I8, Op::Integer { number: 3, large: None });
    assert_eq!(bytes(&module, vec![number])?, b"i\x04\x06");
    Ok(())
  }

  #[test]
  fn literals_and_constants() -> Result<()> {
    let module = Module::default();
    let real = at(types::F64, Op::Real { value: 1.0, text: "1.0".into() });
    assert_eq!(bytes(&module, vec![real])?, b"R\x0c\x00\x00\x00\x00\x00\x00\xf0\x3f");
    let text = at(types::TEXT, Op::Text("hi".into()));
    assert_eq!(bytes(&module, vec![text])?, b"S\x68\x69\x00");
    let yes = at(types::BOOLEAN, Op::Boolean(true));
    let no = at(types::BOOLEAN, Op::Boolean(false));
    assert_eq!(bytes(&module, vec![yes, no])?, b"TB");
    let unit = at(types::EMPTY, Op::Unit);
    let drop = at(types::EMPTY, Op::Drop);
    let duplicate = at(types::EMPTY, Op::Duplicate);
    assert_eq!(bytes(&module, vec![unit, drop, duplicate])?, b"nD2");
    Ok(())
  }

  #[test]
  fn calls_skip_the_skipped_functions() -> Result<()> {
    let module =
      Module { functions: vec![function(false), function(true), function(false)], ..Module::default() };
    assert_eq!(bytes(&module, vec![at(types::EMPTY, Op::Call(2))])?, b"C\x01");
    assert_eq!(bytes(&module, vec![at(types::EMPTY, Op::Call(0))])?, b"C\x00");
    assert!(bytes(&module, vec![at(types::EMPTY, Op::Call(1))]).is_err());
    Ok(())
  }

  #[test]
  fn calls_and_closures() -> Result<()> {
    let module = Module { functions: vec![function(false)], ..with_struct() };
    let reference = at(types::EMPTY, Op::CallReference { arguments: 2 });
    let method = at(types::FIRST_ENUM, Op::Method);
    let closure = at(types::FIRST_ENUM, Op::Closure(0));
    let arrange = at(types::EMPTY, Op::Arrange { order: vec![2, 0, 1] });
    assert_eq!(
      bytes(&module, vec![reference, method, closure, arrange])?,
      b"k\x02M\x20z\x20\x00d\x03\x02\x00\x01"
    );
    assert_eq!(bytes(&module, vec![at(types::EMPTY, Op::Return)])?, b"U");
    Ok(())
  }

  #[test]
  fn natives_are_numbered_in_order() -> Result<()> {
    let module = Module::default();
    let first = at(types::EMPTY, Op::Native("a.b".into()));
    let second = at(types::EMPTY, Op::Native("c".into()));
    assert_eq!(bytes(&module, vec![first, second])?, b"0\x00\x03a.b0\x01\x01c");
    Ok(())
  }
}
