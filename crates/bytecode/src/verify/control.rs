//! Branches, loops, matches and the other ways to leave a region.

use super::TypeKind;
use super::region::{BROKEN, CONTINUED, Check, Context, FALLTHROUGH, RETURNED, Region, Verifier};
use crate::number;
use crate::program::{Expectation, FAILURE_TAG, MAX_BLOCKS, MAX_MEMBERS, SUCCESS_TAG, Type, types};

impl Verifier<'_> {
  /// A binding operand is zero without a payload and slot + 1 otherwise.
  fn bound_region(
    &mut self,
    start: usize,
    end: usize,
    binding: (u32, Type),
    context: Context,
    expected: Type,
  ) -> Check<u8> {
    let saved = self.saved();
    let (slot, payload) = binding;
    if (slot == 0) != (payload == types::EMPTY) {
      return Err("Invalid payload binding");
    }
    if slot != 0 && !self.initialize(slot - 1, payload, None) {
      return Err("Occupied binding slot");
    }
    let exits = self.region(start, end, context, expected)?;
    self.undo(saved);
    Ok(exits)
  }

  pub(super) fn exit(&mut self, region: &mut Region, op: u8) -> Check {
    let single = self.depth(region) == 1;
    let top = self.top();
    match op {
      b'U' => {
        if region.result == types::EMPTY || !single || top != Some(region.result) {
          return Err("Invalid return");
        }
        self.truncate(1);
        region.exits = (region.exits & !FALLTHROUGH) | RETURNED;
      }
      b'J' => {
        if region.loops == 0 || !single || top != Some(types::BOOLEAN) {
          return Err("Invalid loop condition");
        }
        self.truncate(1);
        self.mark_break(region.loops - 1);
        region.exits |= BROKEN;
      }
      b'?' => self.unwrap_value(region, op)?,
      _ => {
        if region.loops == 0 {
          return Err("Loop control outside a loop");
        }
        let distance = self.operand(region, "Missing loop distance")?;
        if distance >= region.loops {
          return Err("Invalid loop distance");
        }
        if op == b'K' {
          self.mark_break(region.loops - distance - 1);
        }
        region.exits = (region.exits & !FALLTHROUGH) | if op == b'K' { BROKEN } else { CONTINUED };
      }
    }
    Ok(())
  }

  fn mark_break(&mut self, depth: u32) {
    if let Some(mark) = self.has_break.get_mut(depth as usize) {
      *mark = true;
    }
  }

  /// The body of a loop. Only a return leaves the code around it.
  fn body(&mut self, region: &mut Region, size: usize, binding: (u32, Type)) -> Check {
    let context = Context { loops: region.loops + 1, ..region.inner() };
    let exits = self.bound_region(region.pc, region.pc + size, binding, context, types::EMPTY)?;
    region.exits |= exits & RETURNED;
    region.pc += size;
    Ok(())
  }

  /// A loop over a list or a text, which stays below the operands of the body.
  pub(super) fn iteration(&mut self, region: &mut Region, op: u8) -> Check {
    let mut element = types::EMPTY;
    if op == b'X' {
      element = self.operand(region, "Missing iteration type")?;
    }
    let slot = self.operand(region, "Missing range slot")?;
    let size = self.size(&mut region.pc, region.end, "Invalid loop size")?;
    let subject = self.top().filter(|_| self.depth(region) == 1);
    if op == b'X' {
      if element != types::CHAR && element != types::U8 {
        return Err("Invalid iteration type");
      }
      if subject != Some(types::TEXT) {
        return Err("Expected text operand");
      }
    } else {
      let member = subject.and_then(|list| self.element_type(list));
      element = member.ok_or("Expected list operand")?;
    }
    if !self.valid_slot(slot) {
      return Err("Invalid variable slot");
    }
    if region.loops == MAX_BLOCKS {
      return Err("Block nesting limit exceeded");
    }
    self.body(region, size, (slot + 1, element))?;
    self.truncate(1);
    Ok(())
  }

  /// A loop without end or over a range.
  pub(super) fn repetition(&mut self, region: &mut Region, op: u8) -> Check {
    let mut binding = (0, types::EMPTY);
    if op != b'P' {
      let index = self.operand(region, "Missing range type")?;
      if self.depth(region) != 2
        || !number::is_integer(index)
        || self.last(region, 2, "Invalid range operands")? != [index, index]
      {
        return Err("Invalid range operands");
      }
      self.truncate(2);
      let slot = self.operand(region, "Missing range slot")?;
      if !self.valid_slot(slot) {
        return Err("Invalid variable slot");
      }
      binding = (slot + 1, index);
    }
    if self.depth(region) != 0 {
      return Err("Invalid loop header");
    }
    let size = self.size(&mut region.pc, region.end, "Invalid loop size")?;
    if region.loops == MAX_BLOCKS {
      return Err("Block nesting limit exceeded");
    }
    let depth = region.loops as usize;
    if let Some(mark) = self.has_break.get_mut(depth) {
      *mark = false;
    }
    self.body(region, size, binding)?;
    if op == b'P' && self.has_break.get(depth) != Some(&true) {
      region.exits &= !FALLTHROUGH;
    }
    Ok(())
  }

  /// The end of a match. Without a result type the arms only run for their
  /// effects.
  fn finish_match(&mut self, region: &mut Region, result: Type, outcomes: u8) {
    region.exits |= outcomes & !FALLTHROUGH;
    if result != types::EMPTY {
      self.push(result);
    } else if outcomes & FALLTHROUGH == 0 {
      region.exits &= !FALLTHROUGH;
    }
  }

  fn match_result(&self, result: Type) -> Check {
    if result != types::EMPTY && !self.valid_type(result) {
      return Err("Invalid match signature");
    }
    Ok(())
  }

  pub(super) fn match_variants(&mut self, region: &mut Region) -> Check {
    let subject = self.pop(region, "Invalid match header")?;
    let info = self.info(subject).filter(|info| info.kind.is_enum());
    let members = info.ok_or("Expected enum subject")?.members.clone();
    let result = self.operand(region, "Invalid match header")?;
    let size = self.size(&mut region.pc, region.end, "Invalid match signature")?;
    self.match_result(result)?;
    let end = region.pc + size;
    let mut seen = [false; MAX_MEMBERS as usize];
    let mut outcomes = 0;
    let mut rest = false;
    for _ in 0..members.len() {
      if rest {
        break;
      }
      let tag = self.unsigned(&mut region.pc, end, "Missing match arm")?;
      // The last arm can take every other variant.
      rest = tag == MAX_MEMBERS;
      let mut payload = types::EMPTY;
      if !rest {
        let invalid = "Invalid match variant";
        payload = *members.get(tag as usize).ok_or(invalid)?;
        let mark = seen.get_mut(tag as usize).filter(|mark| !**mark).ok_or(invalid)?;
        *mark = true;
      }
      let binding = self.unsigned(&mut region.pc, end, "Missing match binding")?;
      let body = self.size(&mut region.pc, end, "Invalid match arm length")?;
      outcomes |=
        self.bound_region(region.pc, region.pc + body, (binding, payload), region.inner(), result)?;
      region.pc += body;
    }
    if region.pc != end {
      return Err("Unexpected match data");
    }
    self.finish_match(region, result, outcomes);
    Ok(())
  }

  /// A match with values, which every region reads from a slot. Each arm has
  /// a test, but the last one takes everything else.
  pub(super) fn match_values(&mut self, region: &mut Region) -> Check {
    let header = "Invalid match header";
    let subject = self.pop(region, header)?;
    let result = self.operand(region, header)?;
    let slot = self.operand(region, "Missing match binding")?;
    if slot == 0 {
      return Err(header);
    }
    let size = self.size(&mut region.pc, region.end, "Invalid match signature")?;
    self.match_result(result)?;
    let end = region.pc + size;
    let binding = (slot, subject);
    let mut outcomes = 0;
    let mut rest = false;
    while !rest {
      let test = self.size(&mut region.pc, end, "Missing match arm")?;
      rest = test == 0;
      if !rest {
        let exits =
          self.bound_region(region.pc, region.pc + test, binding, region.inner(), types::BOOLEAN)?;
        if exits != FALLTHROUGH {
          return Err("Invalid match test");
        }
        region.pc += test;
      }
      let body = self.size(&mut region.pc, end, "Invalid match arm length")?;
      outcomes |= self.bound_region(region.pc, region.pc + body, binding, region.inner(), result)?;
      region.pc += body;
    }
    if region.pc != end {
      return Err("Unexpected match data");
    }
    self.finish_match(region, result, outcomes);
    Ok(())
  }

  /// An if, or an if that matches a variant.
  pub(super) fn branch(&mut self, region: &mut Region, op: u8) -> Check {
    let invalid = "Invalid condition";
    if self.depth(region) != 1 {
      return Err(invalid);
    }
    let condition = self.pop(region, invalid)?;
    let mut binding = (0, types::EMPTY);
    if op == b'm' {
      let tag = self.operand(region, "Missing pattern variant")?;
      let info = self.info(condition).filter(|info| info.kind.is_enum());
      let payload = info.and_then(|info| info.members.get(tag as usize).copied());
      binding.1 = payload.ok_or("Invalid enum pattern")?;
      binding.0 = self.operand(region, "Missing pattern binding")?;
    } else if condition != types::BOOLEAN {
      return Err(invalid);
    }
    let length = "Invalid branch length";
    let yes = self.size(&mut region.pc, region.end, length)?;
    let left = self.bound_region(region.pc, region.pc + yes, binding, region.inner(), types::EMPTY)?;
    region.pc += yes;
    let no = self.size(&mut region.pc, region.end, length)?;
    let right = self.region(region.pc, region.pc + no, region.inner(), types::EMPTY)?;
    region.exits = (region.exits & !FALLTHROUGH) | left | right;
    region.pc += no;
    Ok(())
  }

  /// Takes the value of an Option or a Result.
  pub(super) fn unwrap_value(&mut self, region: &mut Region, op: u8) -> Check {
    let expected = "Expected Option or Result";
    let subject = self.pop(region, "Stack underflow")?;
    let info = self.info(subject).ok_or(expected)?;
    let kind = info.kind;
    if !matches!(kind, TypeKind::Option | TypeKind::Result) {
      return Err(expected);
    }
    let success = *info.members.get(SUCCESS_TAG as usize).ok_or(expected)?;
    let failure = *info.members.get(FAILURE_TAG as usize).ok_or(expected)?;
    if op == b'1' && kind != TypeKind::Option {
      return Err("Expected Option");
    }
    if op == b'?' {
      if self.kind(region.result) != Some(kind)
        || self.member(region.result, FAILURE_TAG as usize) != Some(failure)
      {
        return Err("Invalid propagation target");
      }
      region.exits |= RETURNED;
    } else if op == b'c' {
      let binding = self.operand(region, "Missing fallback binding")?;
      let size = self.size(&mut region.pc, region.end, "Invalid fallback length")?;
      let payload = if binding == 0 { types::EMPTY } else { failure };
      let exits =
        self.bound_region(region.pc, region.pc + size, (binding, payload), region.inner(), success)?;
      region.exits |= exits & !FALLTHROUGH;
      region.pc += size;
    }
    self.push(success);
    Ok(())
  }

  /// The value inside one variant. The machine stops if it is another one.
  pub(super) fn payload(&mut self, region: &mut Region) -> Check {
    let expected = "Expected a variant with a value";
    let subject = self.pop(region, "Stack underflow")?;
    let tag = self.operand(region, expected)?;
    let info = self.info(subject).filter(|info| info.kind.is_enum()).ok_or(expected)?;
    let payload = *info.members.get(tag as usize).filter(|&&ty| ty != types::EMPTY).ok_or(expected)?;
    self.push(payload);
    Ok(())
  }

  /// A block of assert.stops, assert.fails or assert.prints. The expected
  /// text of the first two stays below the operands of the body.
  pub(super) fn expect_block(&mut self, region: &mut Region, op: u8) -> Check {
    if op == b'8' {
      let kind = self.operand(region, "Missing expectation")?;
      if kind > Expectation::Error as u32 {
        return Err("Invalid expectation");
      }
      if self.depth(region) == 0 || self.top() != Some(types::TEXT) {
        return Err("Expected string operand");
      }
    }
    self.block(region, types::EMPTY)?;
    if op == b'8' {
      self.truncate(1);
    } else {
      self.push(types::TEXT);
    }
    Ok(())
  }

  /// A region with its length before it.
  fn block(&mut self, region: &mut Region, expected: Type) -> Check {
    let length = if expected == types::EMPTY { "Invalid block length" } else { "Invalid operand length" };
    let size = self.size(&mut region.pc, region.end, length)?;
    let exits = self.region(region.pc, region.pc + size, region.inner(), expected)?;
    region.exits |= exits & !FALLTHROUGH;
    region.pc += size;
    Ok(())
  }

  /// The right side of && or ||.
  pub(super) fn short_circuit(&mut self, region: &mut Region) -> Check {
    self.expect(region, types::BOOLEAN, "Expected bool operand")?;
    self.block(region, types::BOOLEAN)?;
    self.push(types::BOOLEAN);
    Ok(())
  }
}
