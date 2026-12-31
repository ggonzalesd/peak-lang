//! The instructions of the tests: the selected ones, the cases, the events and
//! the blocks that must stop.

use peak_ir::{Event, Expectation, Instruction, Op};
use peak_source::Result;

use crate::writer::{Writer, misplaced};

/// The code of each event, as the runner reads it.
fn event_code(event: Event) -> u8 {
  match event {
    Event::Waiting => 0,
    Event::Started => 1,
    Event::Passed => 2,
    Event::Skipped => 3,
    Event::NoCase => 4,
  }
}

/// The code of each expectation, as the bytecode reads it.
fn expectation_code(kind: Expectation) -> u8 {
  match kind {
    Expectation::Stop => 0,
    Expectation::Error => 1,
  }
}

impl Writer<'_, '_> {
  pub(crate) fn testing(&mut self, i: &Instruction) -> Result<()> {
    match &i.op {
      Op::Selected { first, count } => {
        self.byte(b'3');
        self.number(u64::from(*first));
        self.number(u64::from(*count));
      }
      Op::Case => self.byte(b'6'),
      Op::Title => self.byte(b'7'),
      Op::Event(event) => {
        self.byte(b'4');
        self.byte(event_code(*event));
      }
      Op::Assert => self.byte(b'5'),
      Op::Stops { kind, body } => {
        self.byte(b'8');
        self.byte(expectation_code(*kind));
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
  use peak_ir::{Event, Expectation, Module, Op};
  use peak_source::Result;

  use crate::support::{at, bytes};

  #[test]
  fn selected_cases_and_titles() -> Result<()> {
    let module = Module::default();
    let selected = at(types::EMPTY, Op::Selected { first: 1, count: 2 });
    let case = at(types::EMPTY, Op::Case);
    let title = at(types::EMPTY, Op::Title);
    let assert = at(types::EMPTY, Op::Assert);
    assert_eq!(bytes(&module, vec![selected, case, title, assert])?, b"3\x01\x02675");
    Ok(())
  }

  #[test]
  fn events_have_their_code() -> Result<()> {
    let module = Module::default();
    let passed = at(types::EMPTY, Op::Event(Event::Passed));
    let no_case = at(types::EMPTY, Op::Event(Event::NoCase));
    assert_eq!(bytes(&module, vec![passed, no_case])?, b"4\x024\x04");
    Ok(())
  }

  #[test]
  fn blocks_that_must_stop() -> Result<()> {
    let module = Module::default();
    let stops = Op::Stops { kind: Expectation::Error, body: vec![at(types::EMPTY, Op::Unit)] };
    assert_eq!(bytes(&module, vec![at(types::EMPTY, stops)])?, b"8\x01\x01n");
    let stop = Op::Stops { kind: Expectation::Stop, body: Vec::new() };
    assert_eq!(bytes(&module, vec![at(types::EMPTY, stop)])?, b"8\x00\x00");
    Ok(())
  }
}
