//! Records, enums, function values, calls and variables.

use super::TypeKind;
use super::region::{Check, Region, Verifier};
use crate::program::{MAX_MEMBERS, types};

impl Verifier<'_> {
  pub(super) fn record(&mut self, region: &mut Region) -> Check {
    let site = region.pc - 1;
    let id = self.operand(region, "Missing struct type")?;
    let info = self.info(id).filter(|info| info.kind == TypeKind::Record);
    let members = info.ok_or("Expected struct type")?.members.clone();
    let count = members.len();
    let operands = self.last(region, count, "Missing struct fields")?.to_vec();
    let mut flat = true;
    let mut seen = [false; MAX_MEMBERS as usize];
    for &value in &operands {
      let index = self.operand(region, "Missing struct fields")? as usize;
      let mark = seen.get_mut(index).filter(|mark| !**mark);
      let Some(mark) = mark.filter(|_| members.get(index) == Some(&value)) else {
        return Err("Invalid struct field");
      };
      *mark = true;
      flat &= value < types::FIRST_ENUM;
    }
    self.truncate(count);
    if flat && region.pc < region.end && self.code.get(region.pc) == Some(&b'V') {
      if let Some(local) = self.local_sites.get_mut(site) {
        *local = true;
      }
      region.candidate = Some(site);
    }
    self.push(id);
    Ok(())
  }

  pub(super) fn field(&mut self, region: &mut Region, op: u8) -> Check {
    if op == b'w' {
      if self.depth(region) < 2 {
        return Err("Missing field assignment operands");
      }
      let index = self.operand(region, "Missing field index")?;
      let invalid = "Invalid field assignment";
      let value = self.pop(region, invalid)?;
      let owner = self.pop(region, invalid)?;
      let field =
        self.kind(owner) == Some(TypeKind::Record) && self.member(owner, index as usize) == Some(value);
      return if field { Ok(()) } else { Err(invalid) };
    }
    if self.depth(region) == 0 {
      return Err("Missing field operand");
    }
    let index = self.operand(region, "Missing field index")?;
    let invalid = "Invalid field access";
    let owner = self.pop(region, invalid)?;
    if self.kind(owner) != Some(TypeKind::Record) {
      return Err(invalid);
    }
    let member = self.member(owner, index as usize).ok_or(invalid)?;
    self.push(member);
    Ok(())
  }

  pub(super) fn variant(&mut self, region: &mut Region) -> Check {
    let truncated = "Truncated enum constructor";
    let id = self.operand(region, truncated)?;
    let tag = self.operand(region, truncated)?;
    let info = self.info(id).filter(|info| info.kind.is_enum());
    let payload = info.and_then(|info| info.members.get(tag as usize).copied());
    let payload = payload.ok_or("Unknown enum variant")?;
    if payload != types::EMPTY {
      self.expect(region, payload, "Invalid variant argument")?;
    }
    self.push(id);
    Ok(())
  }

  /// The type of the receiver of a function.
  fn receiver(&self, function: u32) -> Option<u32> {
    self.functions.get(function as usize)?.parameters.first().copied()
  }

  pub(super) fn method_reference(&mut self, region: &mut Region) -> Check {
    let id = self.operand(region, "Truncated method reference")?;
    let Some(TypeKind::Method { function, bound }) = self.kind(id) else {
      return Err("Invalid method reference");
    };
    if bound {
      let invalid = "Invalid method receiver";
      let value = self.pop(region, invalid)?;
      if self.receiver(function) != Some(value) {
        return Err(invalid);
      }
    }
    self.push(id);
    Ok(())
  }

  pub(super) fn function_value(&mut self, region: &mut Region) -> Check {
    let truncated = "Truncated function value";
    let invalid = "Invalid function value";
    let id = self.operand(region, truncated)?;
    let target = self.operand(region, truncated)?;
    let info = self.info(id).filter(|info| info.kind == TypeKind::Function).ok_or(invalid)?;
    let function = self.functions.get(target as usize).ok_or(invalid)?;
    let Some((&result, parameters)) = info.members.split_last() else { return Err(invalid) };
    // The values that it captured, or its receiver, go first.
    let captured = usize::from(function.parameters.len() == info.members.len());
    if function.parameters.len() - captured.min(function.parameters.len()) != parameters.len()
      || function.result != result
      || function.parameters.get(captured..) != Some(parameters)
    {
      return Err(invalid);
    }
    if captured != 0 {
      let first = self.receiver(target).filter(|&first| self.kind(first) == Some(TypeKind::Record));
      if self.depth(region) == 0 || first.is_none() {
        return Err("Missing captured values");
      }
      let source = self.pop(region, "Missing captured values")?;
      let method = self.kind(source) == Some(TypeKind::Method { function: target, bound: true });
      if Some(source) != first && !method {
        return Err("Invalid captured values");
      }
    }
    self.push(id);
    Ok(())
  }

  pub(super) fn call_value(&mut self, region: &mut Region) -> Check {
    let count = self.operand(region, "Missing method argument count")? as usize;
    if self.depth(region) <= count {
      return Err("Missing method reference");
    }
    let arguments = self.last(region, count, "Missing method reference")?.to_vec();
    self.truncate(count);
    let id = self.pop(region, "Missing method reference")?;
    let info = self.info(id).ok_or("Expected method reference")?;
    let result = match info.kind {
      TypeKind::Function => {
        let Some((&result, parameters)) = info.members.split_last() else {
          return Err("Invalid method argument count");
        };
        if count != parameters.len() {
          return Err("Invalid method argument count");
        }
        if arguments != parameters {
          return Err("Invalid argument type");
        }
        result
      }
      TypeKind::Method { function, bound } => {
        let function = self.functions.get(function as usize).ok_or("Unknown function")?;
        let bound = usize::from(bound);
        if count + bound != function.parameters.len() {
          return Err("Invalid method argument count");
        }
        if function.parameters.get(bound..) != Some(&arguments[..]) {
          return Err("Invalid argument type");
        }
        function.result
      }
      _ => return Err("Expected method reference"),
    };
    self.push(result);
    Ok(())
  }

  pub(super) fn call(&mut self, region: &mut Region) -> Check {
    let id = self.operand(region, "Missing function index")?;
    let function = self.functions.get(id as usize).ok_or("Unknown function")?;
    let count = function.parameters.len();
    let result = function.result;
    let operands = self.last(region, count, "Stack underflow")?;
    if self.functions.get(id as usize).is_none_or(|function| function.parameters != operands) {
      return Err("Invalid argument type");
    }
    self.truncate(count);
    self.push(result);
    Ok(())
  }

  /// Each position of the arguments appears once.
  pub(super) fn arrange(&mut self, region: &mut Region) -> Check {
    let invalid = "Invalid argument order";
    let count = self.operand(region, "Missing argument count")? as usize;
    if count > MAX_MEMBERS as usize {
      return Err(invalid);
    }
    let operands = self.last(region, count, invalid)?.to_vec();
    let mut used = [false; MAX_MEMBERS as usize];
    let mut moved = Vec::with_capacity(count);
    for _ in 0..count {
      let source = self.operand(region, "Missing argument position")? as usize;
      let value = operands.get(source).ok_or(invalid)?;
      let mark = used.get_mut(source).filter(|mark| !**mark).ok_or(invalid)?;
      *mark = true;
      moved.push(*value);
    }
    self.truncate(count);
    self.stack.extend(moved);
    Ok(())
  }

  pub(super) fn stack_instruction(&mut self, region: &mut Region, op: u8) -> Check {
    let underflow = "Stack underflow";
    if op == b'D' {
      self.pop(region, underflow)?;
    } else {
      let &[top] = self.last(region, 1, underflow)? else { return Err(underflow) };
      self.push(top);
    }
    Ok(())
  }

  pub(super) fn variable(&mut self, region: &mut Region, op: u8) -> Check {
    let underflow = "Stack underflow";
    let missing = if matches!(op, b'g' | b'h') { "Missing global index" } else { "Missing variable slot" };
    let index = self.operand(region, missing)?;
    match op {
      b'V' => {
        let value = self.pop(region, underflow)?;
        if !self.initialize(index, value, region.candidate.take()) {
          return Err("Occupied or invalid variable slot");
        }
      }
      b't' | b'L' => self.load(region, op, index)?,
      b's' => {
        let invalid = "Invalid variable assignment";
        if self.depth(region) == 0 {
          return Err(underflow);
        }
        let slot = self.slot(index).ok_or(invalid)?;
        self.expect(region, slot.kind, invalid)?;
      }
      b'g' => {
        let kind = *self.globals.get(index as usize).ok_or("Unknown global variable")?;
        self.push(kind);
      }
      _ => {
        if self.depth(region) == 0 {
          return Err(underflow);
        }
        let invalid = "Invalid global assignment";
        let kind = *self.globals.get(index as usize).ok_or(invalid)?;
        self.expect(region, kind, invalid)?;
      }
    }
    Ok(())
  }

  fn load(&mut self, region: &mut Region, op: u8, index: u32) -> Check {
    let local = self.slot(index).ok_or("Uninitialized variable")?;
    if op == b't' && self.kind(local.kind) != Some(TypeKind::Record) {
      return Err("Expected a struct to move");
    }
    // A move into another binding forwards the same proof. Every other use
    // except a field read may expose the record identity.
    if let Some(site) = local.site {
      let next = if region.pc < region.end { self.code.get(region.pc).copied() } else { None };
      if op == b't' && next == Some(b'V') {
        region.candidate = Some(site);
      } else if (op != b'L' || next != Some(b'f'))
        && let Some(local) = self.local_sites.get_mut(site)
      {
        *local = false;
      }
    }
    self.push(local.kind);
    Ok(())
  }
}
