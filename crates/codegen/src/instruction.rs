//! Sends each instruction to the group of its subject.

use peak_ir::{Instruction, Op};
use peak_source::Result;

use crate::writer::Writer;

impl Writer<'_, '_> {
  pub(crate) fn instruction(&mut self, i: &Instruction) -> Result<()> {
    match &i.op {
      Op::Integer { .. } | Op::Real { .. } | Op::Decimal(_) | Op::Text(_) | Op::Boolean(_) => {
        self.constant(i)
      }
      Op::Unit | Op::Drop | Op::Duplicate => self.constant(i),
      Op::Call(_)
      | Op::CallReference { .. }
      | Op::Method
      | Op::Closure(_)
      | Op::Native(_)
      | Op::Foreign(_)
      | Op::Arrange { .. }
      | Op::Return
      | Op::Begin { .. }
      | Op::Await
      | Op::Own
      | Op::Hold
      | Op::AwaitOpen
      | Op::Leave
      | Op::Pending
      | Op::Settle { .. }
      | Op::Cancel
      | Op::Pause
      | Op::Now
      | Op::Host { .. }
      | Op::Generate { .. }
      | Op::Output
      | Op::Outcome
      | Op::Yield
      | Op::Resume
      | Op::Retire
      | Op::Advance { .. }
      | Op::Finish => self.call(i),
      Op::Launch(_) | Op::Freeze | Op::Copy { .. } | Op::Guard(_) | Op::Cell(_) => self.parallel(i),
      Op::Struct { .. } | Op::Field(_) | Op::SetField(_) | Op::Variant(_) | Op::Payload(_) => self.record(i),
      Op::Get { .. } | Op::Set(_) | Op::Assign(_) | Op::Move(_) | Op::Capture { .. } | Op::Box { .. } => {
        self.variable(i)
      }
      Op::If { .. }
      | Op::IfVariant { .. }
      | Op::Match(_)
      | Op::MatchValue { .. }
      | Op::And(_)
      | Op::Or(_)
      | Op::Loop(_)
      | Op::Range { .. }
      | Op::Each { .. }
      | Op::EachItem { .. }
      | Op::Test
      | Op::Break(_)
      | Op::Continue(_)
      | Op::Unwrap
      | Op::UnwrapOption
      | Op::Propagate
      | Op::Recover { .. } => self.control(i),
      Op::List { .. }
      | Op::Fill
      | Op::Index
      | Op::IndexArray
      | Op::IndexKeep
      | Op::SetIndex
      | Op::ListMethod { .. } => self.list(i),
      Op::TextMethod(_) | Op::Concat(_) | Op::Format(_) | Op::Parse => self.text(i),
      Op::ReadLine | Op::Write | Op::WriteError | Op::Prints(_) => self.output(i),
      Op::Selected { .. } | Op::Case | Op::Title | Op::Event(_) | Op::Assert | Op::Stops { .. } => {
        self.testing(i)
      }
      Op::Arithmetic(_)
      | Op::Compare { .. }
      | Op::Negate
      | Op::BitNot
      | Op::Not
      | Op::Convert { .. }
      | Op::ConvertChecked { .. }
      | Op::Wrap { .. }
      | Op::Hash(_) => self.arithmetic(i),
    }
  }
}
