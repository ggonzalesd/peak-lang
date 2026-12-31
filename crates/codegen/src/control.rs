//! Branches, matches, loops, the blocks of each and the unwrap operations.

use peak_bytecode::program::{Type, types};
use peak_ir::{Instruction, Op, Slot, ValueCase, VariantCase};
use peak_source::Result;

use crate::writer::{Writer, misplaced};

impl Writer<'_, '_> {
  pub(crate) fn control(&mut self, i: &Instruction) -> Result<()> {
    match &i.op {
      Op::If { body, otherwise } => {
        self.byte(b'I');
        self.body(body)?;
        self.body(otherwise)?;
      }
      Op::IfVariant { tag, slot, body, otherwise } => {
        self.byte(b'm');
        self.number(u64::from(*tag));
        let payload = if i.ty == types::EMPTY { 0 } else { self.slot_plus_one(*slot)? };
        self.number(payload);
        self.body(body)?;
        self.body(otherwise)?;
      }
      Op::Match(cases) => self.match_variants(i.ty, cases)?,
      Op::MatchValue { slot, cases } => self.match_values(i.ty, *slot, cases)?,
      Op::And(body) => {
        self.byte(b'a');
        self.body(body)?;
      }
      Op::Or(body) => {
        self.byte(b'o');
        self.body(body)?;
      }
      Op::Loop(body) => {
        self.byte(b'P');
        self.body(body)?;
      }
      Op::Range { slot, number, inclusive, body } => self.range(*slot, *number, *inclusive, body)?,
      Op::Each { slot, kind, body } => {
        self.byte(b'X');
        self.byte(*kind);
        self.relative_number(*slot)?;
        self.body(body)?;
      }
      Op::EachItem { slot, body } => {
        self.slot(b':', *slot)?;
        self.body(body)?;
      }
      Op::Test => self.byte(b'J'),
      Op::Break(count) => self.jump(b'K', *count),
      Op::Continue(count) => self.jump(b'A', *count),
      Op::Unwrap => self.byte(b'u'),
      Op::UnwrapOption => self.byte(b'1'),
      Op::Propagate => self.byte(b'?'),
      Op::Recover { slot, body } => {
        self.byte(b'c');
        let number = match slot {
          Some(slot) => self.slot_plus_one(*slot)?,
          None => 0,
        };
        self.number(number);
        self.body(body)?;
      }
      _ => return Err(misplaced()),
    }
    Ok(())
  }

  fn relative_number(&mut self, slot: Slot) -> Result<()> {
    let number = self.relative(slot)?;
    self.number(number);
    Ok(())
  }

  fn jump(&mut self, code: u8, count: u32) {
    self.byte(code);
    self.number(u64::from(count));
  }

  /// The variants of a match: each arm has its tag, its payload slot and its
  /// body, and all of them are sized together.
  fn match_variants(&mut self, ty: Type, cases: &[VariantCase]) -> Result<()> {
    self.byte(b'j');
    self.file_type(ty)?;
    self.sized(|arms| {
      for case in cases {
        arms.number(u64::from(case.tag));
        let payload = match case.slot {
          Some(slot) => arms.slot_plus_one(slot)?,
          None => 0,
        };
        arms.number(payload);
        arms.body(&case.body)?;
      }
      Ok(())
    })
  }

  /// Each arm has the test that gives a bool, then its body.
  fn match_values(&mut self, ty: Type, slot: Slot, cases: &[ValueCase]) -> Result<()> {
    self.byte(b'.');
    self.file_type(ty)?;
    let number = self.slot_plus_one(slot)?;
    self.number(number);
    self.sized(|arms| {
      for case in cases {
        arms.body(&case.test)?;
        arms.body(&case.body)?;
      }
      Ok(())
    })
  }

  fn range(&mut self, slot: Slot, number: Type, inclusive: bool, body: &[Instruction]) -> Result<()> {
    self.byte(if inclusive { b'H' } else { b'G' });
    self.small(number)?;
    self.relative_number(slot)?;
    self.body(body)
  }
}

#[cfg(test)]
mod tests {
  use peak_bytecode::program::types;
  use peak_ir::{Module, Op, ValueCase, VariantCase};
  use peak_source::Result;

  use crate::support::{at, bytes, with_struct};

  #[test]
  fn branches_and_loops() -> Result<()> {
    let module = Module::default();
    let unit = at(types::EMPTY, Op::Unit);
    let drop = at(types::EMPTY, Op::Drop);
    let branch = at(types::EMPTY, Op::If { body: vec![unit.clone()], otherwise: Vec::new() });
    assert_eq!(bytes(&module, vec![branch])?, b"I\x01n\x00");
    let and = at(types::BOOLEAN, Op::And(vec![at(types::BOOLEAN, Op::Boolean(true))]));
    let or = at(types::BOOLEAN, Op::Or(vec![at(types::BOOLEAN, Op::Boolean(false))]));
    assert_eq!(bytes(&module, vec![and, or])?, b"a\x01To\x01B");
    let looping = at(types::EMPTY, Op::Loop(Vec::new()));
    assert_eq!(bytes(&module, vec![looping])?, b"P\x00");
    let body = vec![drop];
    assert_eq!(
      bytes(&module, vec![at(types::EMPTY, Op::If { body, otherwise: vec![unit] })])?,
      b"I\x01D\x01n"
    );
    Ok(())
  }

  #[test]
  fn variant_tests_write_the_payload_slot() -> Result<()> {
    let module = Module::default();
    let drop = at(types::EMPTY, Op::Drop);
    let with_payload = Op::IfVariant { tag: 2, slot: 4, body: vec![drop.clone()], otherwise: Vec::new() };
    assert_eq!(bytes(&module, vec![at(types::INTEGER, with_payload)])?, b"m\x02\x05\x01D\x00");
    let without = Op::IfVariant { tag: 2, slot: 4, body: Vec::new(), otherwise: Vec::new() };
    assert_eq!(bytes(&module, vec![at(types::EMPTY, without)])?, b"m\x02\x00\x00\x00");
    Ok(())
  }

  #[test]
  fn match_arms_are_sized_together() -> Result<()> {
    let module = with_struct();
    let arms = vec![
      VariantCase { tag: 0, slot: Some(1), body: vec![at(types::EMPTY, Op::Unit)] },
      VariantCase { tag: 1, slot: None, body: Vec::new() },
    ];
    let matched = at(types::FIRST_ENUM, Op::Match(arms));
    assert_eq!(bytes(&module, vec![matched])?, b"j\x20\x07\x00\x02\x01n\x01\x00\x00");
    Ok(())
  }

  #[test]
  fn match_values_test_then_body() -> Result<()> {
    let module = Module::default();
    let cases = vec![ValueCase {
      test: vec![at(types::BOOLEAN, Op::Boolean(true))],
      body: vec![at(types::EMPTY, Op::Unit)],
    }];
    let matched = at(types::INTEGER, Op::MatchValue { slot: 2, cases });
    assert_eq!(bytes(&module, vec![matched])?, b".\x01\x03\x04\x01T\x01n");
    let rest = vec![ValueCase { test: Vec::new(), body: vec![at(types::EMPTY, Op::Unit)] }];
    let other = at(types::INTEGER, Op::MatchValue { slot: 0, cases: rest });
    assert_eq!(bytes(&module, vec![other])?, b".\x01\x01\x03\x00\x01n");
    Ok(())
  }

  #[test]
  fn ranges_and_each_loops() -> Result<()> {
    let module = Module::default();
    let range = |inclusive| Op::Range { slot: 1, number: types::INTEGER, inclusive, body: Vec::new() };
    assert_eq!(bytes(&module, vec![at(types::EMPTY, range(true))])?, b"H\x01\x01\x00");
    assert_eq!(bytes(&module, vec![at(types::EMPTY, range(false))])?, b"G\x01\x01\x00");
    let each = Op::Each { slot: 0, kind: 2, body: vec![at(types::EMPTY, Op::Test)] };
    assert_eq!(bytes(&module, vec![at(types::EMPTY, each)])?, b"X\x02\x00\x01J");
    let item = Op::EachItem { slot: 0, body: Vec::new() };
    assert_eq!(bytes(&module, vec![at(types::EMPTY, item)])?, b":\x00\x00");
    Ok(())
  }

  #[test]
  fn jumps_and_unwraps() -> Result<()> {
    let module = Module::default();
    let ops = [Op::Test, Op::Break(1), Op::Continue(0), Op::Unwrap, Op::UnwrapOption, Op::Propagate];
    let instructions = ops.into_iter().map(|op| at(types::EMPTY, op)).collect();
    assert_eq!(bytes(&module, instructions)?, b"JK\x01A\x00u1?");
    Ok(())
  }

  #[test]
  fn recover_writes_the_error_slot_plus_one() -> Result<()> {
    let module = Module::default();
    let none = Op::Recover { slot: None, body: Vec::new() };
    assert_eq!(bytes(&module, vec![at(types::EMPTY, none)])?, b"c\x00\x00");
    let some = Op::Recover { slot: Some(2), body: vec![at(types::EMPTY, Op::Unit)] };
    assert_eq!(bytes(&module, vec![at(types::EMPTY, some)])?, b"c\x03\x01n");
    Ok(())
  }
}
