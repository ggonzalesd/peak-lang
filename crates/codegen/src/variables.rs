//! Variables, captured values and the boxes of shared variables.

use peak_bytecode::program::Type;
use peak_ir::{BoxId, Holder, Instruction, Op, Place, Slot};
use peak_source::Result;

use crate::writer::{Writer, misplaced};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
  Get,
  Set,
  Assign,
  Move,
}

impl Writer<'_, '_> {
  pub(crate) fn variable(&mut self, i: &Instruction) -> Result<()> {
    match &i.op {
      Op::Get { place, unopened } => self.access(Access::Get, place, *unopened),
      Op::Set(place) => self.access(Access::Set, place, false),
      Op::Assign(place) => self.access(Access::Assign, place, false),
      // The checker never sets the flag of a move, so the record is opened.
      Op::Move(place) => self.access(Access::Move, place, false),
      Op::Capture { index, shared, unopened } => self.capture(*index, *shared, *unopened),
      Op::Box { holder, shared } => self.box_holder(holder, *shared),
      _ => Err(misplaced()),
    }
  }

  fn access(&mut self, access: Access, place: &Place, unopened: bool) -> Result<()> {
    if access != Access::Move
      && let Some(variable) = place.variable
      && let Some(index) = self.global(variable)?
    {
      self.byte(if access == Access::Get { b'g' } else { b'h' });
      self.number(u64::from(index));
      return Ok(());
    }
    if let Some(shared) = place.shared
      && let Some(record) = self.box_record(shared)?
    {
      return self.shared_access(access, place.slot, record, unopened);
    }
    let code = match access {
      Access::Get => b'L',
      Access::Set => b'V',
      Access::Assign => b's',
      Access::Move => b't',
    };
    self.slot(code, place.slot)
  }

  /// A shared variable lives in a record in its slot.
  fn shared_access(&mut self, access: Access, slot: Slot, record: Type, unopened: bool) -> Result<()> {
    match access {
      Access::Assign => {
        self.byte(b'w');
        self.byte(0);
        Ok(())
      }
      Access::Set => {
        self.byte(b'F');
        self.file_type(record)?;
        self.byte(0);
        self.slot(b'V', slot)
      }
      Access::Get | Access::Move => {
        self.slot(b'L', slot)?;
        if !unopened {
          self.byte(b'f');
          self.byte(0);
        }
        Ok(())
      }
    }
  }

  /// Reads a captured value, which is a field of the record in the first slot.
  fn capture(&mut self, index: u32, shared: Option<BoxId>, unopened: bool) -> Result<()> {
    self.capture_field(index)?;
    let shared = match shared {
      Some(id) => self.box_record(id)?.is_some(),
      None => false,
    };
    if unopened || !shared {
      return Ok(());
    }
    self.byte(b'f');
    self.byte(0);
    Ok(())
  }

  fn capture_field(&mut self, index: u32) -> Result<()> {
    self.slot(b'L', 0)?;
    self.byte(b'f');
    self.number(u64::from(index));
    Ok(())
  }

  /// Only a shared variable needs its record below the value of an assignment.
  fn box_holder(&mut self, holder: &Holder, shared: BoxId) -> Result<()> {
    if self.box_record(shared)?.is_none() {
      return Ok(());
    }
    match holder {
      Holder::Captured(index) => self.capture_field(*index),
      Holder::Slot(slot) => self.slot(b'L', *slot),
    }
  }
}

#[cfg(test)]
mod tests {
  use peak_bytecode::program::types;
  use peak_ir::{BoxInfo, Holder, Module, Op, Place, Variable};
  use peak_source::Result;

  use crate::support::{at, bytes, with_struct};

  /// Variable 0 is global 3 and its box is shared. Box 1 is not shared.
  fn module() -> Module {
    Module {
      variables: vec![Variable { global: Some(3) }, Variable { global: None }],
      boxes: vec![BoxInfo { record: Some(types::FIRST_ENUM) }, BoxInfo { record: None }],
      ..with_struct()
    }
  }

  fn place(slot: u32, variable: Option<u32>, shared: Option<u32>) -> Place {
    Place { slot, variable, shared }
  }

  #[test]
  fn globals_use_their_number() -> Result<()> {
    let module = module();
    let global = place(0, Some(0), None);
    let get = at(types::EMPTY, Op::Get { place: global, unopened: false });
    let set = at(types::EMPTY, Op::Set(global));
    let assign = at(types::EMPTY, Op::Assign(global));
    assert_eq!(bytes(&module, vec![get, set, assign])?, b"g\x03h\x03h\x03");
    // A move never uses a global number.
    let moved = at(types::EMPTY, Op::Move(place(1, Some(0), None)));
    assert_eq!(bytes(&module, vec![moved])?, b"t\x01");
    Ok(())
  }

  #[test]
  fn locals_use_their_slot() -> Result<()> {
    let module = module();
    let local = |op| at(types::EMPTY, op);
    let plain = place(2, None, None);
    let get = local(Op::Get { place: plain, unopened: false });
    let set = local(Op::Set(plain));
    let assign = local(Op::Assign(plain));
    let moved = local(Op::Move(plain));
    assert_eq!(bytes(&module, vec![get, set, assign, moved])?, b"L\x02V\x02s\x02t\x02");
    // A box that is not shared is a plain local.
    let unshared = place(2, None, Some(1));
    assert_eq!(bytes(&module, vec![local(Op::Assign(unshared))])?, b"s\x02");
    Ok(())
  }

  #[test]
  fn shared_variables_go_through_their_record() -> Result<()> {
    let module = module();
    let shared = place(2, None, Some(0));
    let opened = at(types::EMPTY, Op::Get { place: shared, unopened: false });
    let closed = at(types::EMPTY, Op::Get { place: shared, unopened: true });
    assert_eq!(bytes(&module, vec![opened])?, b"L\x02f\x00");
    assert_eq!(bytes(&module, vec![closed])?, b"L\x02");
    assert_eq!(bytes(&module, vec![at(types::EMPTY, Op::Set(shared))])?, b"F\x20\x00V\x02");
    assert_eq!(bytes(&module, vec![at(types::EMPTY, Op::Assign(shared))])?, b"w\x00");
    assert_eq!(bytes(&module, vec![at(types::EMPTY, Op::Move(shared))])?, b"L\x02f\x00");
    Ok(())
  }

  #[test]
  fn captured_values_are_fields_of_the_first_slot() -> Result<()> {
    let module = module();
    let plain = at(types::EMPTY, Op::Capture { index: 2, shared: None, unopened: false });
    assert_eq!(bytes(&module, vec![plain])?, b"L\x00f\x02");
    let shared = at(types::EMPTY, Op::Capture { index: 2, shared: Some(0), unopened: false });
    assert_eq!(bytes(&module, vec![shared])?, b"L\x00f\x02f\x00");
    let closed = at(types::EMPTY, Op::Capture { index: 2, shared: Some(0), unopened: true });
    assert_eq!(bytes(&module, vec![closed])?, b"L\x00f\x02");
    Ok(())
  }

  #[test]
  fn a_box_is_written_only_for_a_shared_variable() -> Result<()> {
    let module = module();
    let captured = Holder::Captured(1);
    let boxed = |holder, shared| at(types::EMPTY, Op::Box { holder, shared });
    assert_eq!(bytes(&module, vec![boxed(captured, 0)])?, b"L\x00f\x01");
    assert_eq!(bytes(&module, vec![boxed(Holder::Slot(3), 0)])?, b"L\x03");
    assert_eq!(bytes(&module, vec![boxed(Holder::Slot(3), 1)])?, b"");
    Ok(())
  }
}
