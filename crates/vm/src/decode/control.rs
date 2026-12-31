//! Regions with jumps: loops, branches, matches and blocks.

use std::num::NonZeroU32;

use peak_bytecode::program::{Expectation, MAX_MEMBERS, types};

use super::{BROKEN, Decoded, Decoder};
use crate::op::{MatchArm, MatchTable, Op};

/// The jumps of a loop whose targets are not known yet.
#[derive(Default)]
pub(super) struct Loop {
  breaks: Vec<usize>,
  continues: Vec<usize>,
}

impl Decoder<'_> {
  /// Points the jump at `index` to `target`.
  fn patch(&mut self, index: usize, target: u32) -> Decoded {
    match self.code.ops.get_mut(index).ok_or(BROKEN)? {
      Op::Jump(to)
      | Op::BreakIfNot(to)
      | Op::Test(to)
      | Op::JumpIfNot { target: to, .. }
      | Op::CompareJump { target: to, .. }
      | Op::IfVariant { target: to, .. }
      | Op::And { end: to, .. }
      | Op::Or { end: to, .. }
      | Op::Catch { end: to, .. }
      | Op::Expect { end: to, .. }
      | Op::Break { target: to, .. }
      | Op::Continue { target: to, .. } => *to = target,
      _ => return Err(BROKEN),
    }
    Ok(())
  }

  /// Points the jump at `index` to the next instruction.
  fn land(&mut self, index: usize) -> Decoded {
    let here = self.here()?;
    self.label = here as usize;
    self.patch(index, here)
  }

  /// A region inside the current one, up to `end`.
  fn region(&mut self, end: usize) -> Decoded {
    let at = self.at;
    self.level += 1;
    self.until(end)?;
    self.level -= 1;
    // The instructions after it belong to the one that contains it.
    self.at = at;
    Ok(())
  }

  pub(super) fn exit(&mut self, op: u8) -> Decoded {
    match op {
      b'U' => {
        self.emit(Op::Return);
      }
      b'?' => {
        self.emit(Op::Try);
      }
      b'J' => {
        let index = self.emit(Op::BreakIfNot(0));
        self.loops.last_mut().ok_or(BROKEN)?.breaks.push(index);
      }
      _ => {
        let distance = self.small()?;
        let jump =
          if op == b'K' { Op::Break { distance, target: 0 } } else { Op::Continue { distance, target: 0 } };
        let index = self.emit(jump);
        let outer = self.loops.len().checked_sub(usize::from(distance) + 1).ok_or(BROKEN)?;
        let found = self.loops.get_mut(outer).ok_or(BROKEN)?;
        if op == b'K' { found.breaks.push(index) } else { found.continues.push(index) }
      }
    }
    Ok(())
  }

  /// The body of a loop and the instruction at its end that goes back to it.
  /// Returns the index of that instruction.
  fn body(&mut self, next: impl FnOnce(u32, u16) -> Op) -> Decoded<(u32, Loop)> {
    let end = self.end()?;
    let body = self.here()?;
    self.loops.push(Loop::default());
    let level = self.level + 1;
    self.region(end)?;
    let found = self.loops.pop().ok_or(BROKEN)?;
    let at_next = self.here()?;
    self.emit(next(body, level));
    Ok((at_next, found))
  }

  /// Breaks leave after the loop and continues go to `next`.
  fn close(&mut self, found: Loop, next: u32) -> Decoded {
    for index in found.breaks {
      self.land(index)?;
    }
    for index in found.continues {
      self.patch(index, next)?;
    }
    Ok(())
  }

  pub(super) fn repetition(&mut self, op: u8) -> Decoded {
    if op == b'P' {
      self.emit(Op::Forever { level: self.level + 1 });
      let (next, found) = self.body(|body, level| Op::Repeat { body, level })?;
      return self.close(found, next);
    }
    let unsigned = self.operand()? == types::U64;
    let slot = self.operand()?;
    self.emit(Op::Range { inclusive: op == b'H', unsigned });
    let first = self.emit(Op::Jump(0));
    let (next, found) = self.body(|body, level| Op::RangeNext { slot, body, level })?;
    self.patch(first, next)?;
    self.close(found, next)
  }

  /// A loop over a list or a text, which is dropped at the end.
  pub(super) fn iteration(&mut self, op: u8) -> Decoded {
    let bytes = op == b'X' && self.operand()? == types::U8;
    let slot = self.operand()?;
    self.emit(if op == b'X' { Op::TextLoop } else { Op::ListLoop });
    let first = self.emit(Op::Jump(0));
    let (next, found) = self.body(|body, level| {
      if op == b'X' { Op::TextNext { slot, body, level, bytes } } else { Op::ListNext { slot, body, level } }
    })?;
    self.patch(first, next)?;
    self.close(found, next)?;
    self.emit(Op::Drop);
    Ok(())
  }

  pub(super) fn branch(&mut self, op: u8) -> Decoded {
    let level = self.level + 1;
    let condition = if op == b'm' {
      let tag = self.small()?;
      let binding = self.binding()?;
      Op::IfVariant { tag, binding, target: 0, level }
    } else {
      Op::JumpIfNot { target: 0, level }
    };
    let test = self.emit(condition);
    let yes = self.end()?;
    self.region(yes)?;
    let skip = self.emit(Op::Jump(0));
    self.land(test)?;
    let no = self.end()?;
    self.region(no)?;
    self.land(skip)
  }

  pub(super) fn match_variants(&mut self) -> Decoded {
    self.operand()?; // Only the verifier uses the result type.
    let end = self.end()?;
    let table = self.code.matches.len();
    self.code.matches.push(MatchTable::default());
    let index = u32::try_from(table).map_err(|_| BROKEN)?;
    self.emit(Op::Match { table: index, level: self.level + 1 });
    let mut arms = Vec::new();
    let mut skips = Vec::new();
    while self.pc < end {
      let tag = self.operand()?.min(MAX_MEMBERS);
      let binding = self.binding()?;
      let body = self.end()?;
      let target = self.here()?;
      arms.push(MatchArm { tag, binding, target });
      self.region(body)?;
      skips.push(self.emit(Op::Jump(0)));
    }
    for skip in skips {
      self.land(skip)?;
    }
    let after = self.here()?;
    *self.code.matches.get_mut(table).ok_or(BROKEN)? = MatchTable { arms, end: after };
    Ok(())
  }

  pub(super) fn match_values(&mut self) -> Decoded {
    self.operand()?; // The result type.
    let slot = self.binding()?.map(NonZeroU32::get).ok_or(BROKEN)? - 1;
    let end = self.end()?;
    self.emit(Op::Check { level: self.level + 1 });
    let mut skips = Vec::new();
    while self.pc < end {
      // The last arm has no test.
      let test = self.end()?;
      let mut next = None;
      if test > self.pc {
        self.emit(Op::Bind(slot));
        self.region(test)?;
        next = Some(self.emit(Op::Test(0)));
      }
      self.emit(Op::Unbind(slot));
      let body = self.end()?;
      self.region(body)?;
      skips.push(self.emit(Op::Jump(0)));
      if let Some(next) = next {
        self.land(next)?;
      }
    }
    for skip in skips {
      self.land(skip)?;
    }
    Ok(())
  }

  pub(super) fn fallback(&mut self) -> Decoded {
    let binding = self.binding()?;
    let catch = self.emit(Op::Catch { binding, end: 0, level: self.level + 1 });
    let end = self.end()?;
    self.region(end)?;
    self.land(catch)
  }

  pub(super) fn short_circuit(&mut self, op: u8) -> Decoded {
    let level = self.level + 1;
    let jump = if op == b'a' { Op::And { end: 0, level } } else { Op::Or { end: 0, level } };
    let test = self.emit(jump);
    let end = self.end()?;
    self.region(end)?;
    self.land(test)
  }

  /// A block of assert.stops, assert.fails or assert.prints.
  pub(super) fn expect_block(&mut self, op: u8) -> Decoded {
    let level = self.level + 1;
    let start = if op == b'8' {
      let error = self.operand()? == Expectation::Error as u32;
      Op::Expect { error, level, end: 0 }
    } else {
      Op::Capture { level }
    };
    let first = self.emit(start);
    let end = self.end()?;
    self.region(end)?;
    if op == b'8' {
      self.emit(Op::EndExpect);
      self.land(first)
    } else {
      self.emit(Op::EndCapture);
      Ok(())
    }
  }
}
