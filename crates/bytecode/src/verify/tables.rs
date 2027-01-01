//! The tables of types, functions and globals at the start of the code.

use super::region::{Check, Verifier};
use super::{Function, TypeInfo, TypeKind};
use crate::program::{MAX_MEMBERS, MAX_TAGS, Type, types};

impl Verifier<'_> {
  /// The count at the start of a table. Each entry takes at least a byte.
  fn count(&self, pc: &mut usize, missing: &'static str, invalid: &'static str) -> Check<usize> {
    let end = self.code.len();
    let count = self.unsigned(pc, end, missing)? as usize;
    if count > end.saturating_sub(*pc) { Err(invalid) } else { Ok(count) }
  }

  pub(super) fn type_table(&mut self, pc: &mut usize) -> Check {
    let count = self.count(pc, "Missing type table", "Invalid type count")?;
    for _ in 0..count {
      self.offset = *pc;
      let info = self.type_entry(pc, count)?;
      self.types.push(info);
    }
    self.check_heights()
  }

  fn type_entry(&self, pc: &mut usize, count: usize) -> Check<TypeInfo> {
    let end = self.code.len();
    let &tag = self.code.get(*pc).ok_or("Truncated type table")?;
    *pc += 1;
    if tag == b'M' {
      let function = self.unsigned(pc, end, "Truncated method type")?;
      let bound = self.unsigned(pc, end, "Truncated method type")?;
      if bound > 1 {
        return Err("Invalid method type");
      }
      let kind = TypeKind::Method { function, bound: bound != 0 };
      return Ok(TypeInfo { kind, members: Vec::new(), frozen: false });
    }
    let mut kind = match tag {
      b'R' | b'r' => TypeKind::Record,
      b'Q' => TypeKind::Enum,
      b'q' => TypeKind::Option,
      b'd' => TypeKind::Result,
      b'l' => TypeKind::List,
      b'a' => TypeKind::Array { length: 0 },
      b't' => TypeKind::Task,
      b'c' => TypeKind::Function,
      _ => return Err("Unknown type kind"),
    };
    let size = self.unsigned(pc, end, "Truncated type definition")?;
    // The calls of a mock have an empty struct if the method takes nothing.
    if (size == 0 && kind != TypeKind::Record)
      || size > MAX_MEMBERS
      || size as usize > end.saturating_sub(*pc)
    {
      return Err("Invalid member count");
    }
    let members = self.members(pc, kind, size, count)?;
    let second = members.get(1).copied().unwrap_or(types::EMPTY);
    if matches!(kind, TypeKind::Option | TypeKind::Result)
      && (size != 2
        || members.first() == Some(&types::EMPTY)
        || (kind == TypeKind::Option) != (second == types::EMPTY))
    {
      return Err("Invalid standard enum");
    }
    if kind.is_list() && size != 1 {
      return Err("Invalid list type");
    }
    if kind == TypeKind::Task && size != 1 {
      return Err("Invalid task type");
    }
    if let TypeKind::Array { .. } = kind {
      let length = self.unsigned(pc, end, "Truncated type definition")?;
      if length == 0 {
        return Err("Invalid array length");
      }
      kind = TypeKind::Array { length };
    }
    Ok(TypeInfo { kind, members, frozen: tag == b'r' })
  }

  fn members(&self, pc: &mut usize, kind: TypeKind, size: u32, count: usize) -> Check<Vec<Type>> {
    let needed = matches!(kind, TypeKind::Record | TypeKind::Task | TypeKind::Function) || kind.is_list();
    let mut members = Vec::with_capacity(size as usize);
    for _ in 0..size {
      let member = self.unsigned(pc, self.code.len(), "Truncated type definition")?;
      if needed && member == types::EMPTY {
        return Err("Missing field type");
      }
      // Types can refer to later entries and to themselves.
      if member >= types::FIRST_ENUM && (member - types::FIRST_ENUM) as usize >= count {
        return Err("Invalid member type");
      }
      members.push(member);
    }
    Ok(members)
  }

  /// A record ends the chain of tags. Heights that keep growing belong to an
  /// enum that contains itself directly.
  fn check_heights(&self) -> Check {
    let mut heights = vec![0u32; self.types.len()];
    let mut changed = true;
    while changed {
      changed = false;
      for (index, info) in self.types.iter().enumerate() {
        if !info.kind.is_enum() {
          continue;
        }
        let inner = info.members.iter().filter_map(|&member| {
          let index = member.checked_sub(types::FIRST_ENUM)?;
          heights.get(index as usize).copied()
        });
        let height = inner.max().unwrap_or(0).saturating_add(1);
        if height > MAX_TAGS {
          return Err("Enum nesting limit exceeded");
        }
        if let Some(entry) = heights.get_mut(index)
          && *entry != height
        {
          *entry = height;
          changed = true;
        }
      }
    }
    Ok(())
  }

  pub(super) fn function_table(&mut self, pc: &mut usize) -> Check {
    self.offset = *pc;
    let count = self.count(pc, "Missing function table", "Invalid function count")?;
    for _ in 0..count {
      self.offset = *pc;
      let function = self.signature(pc)?;
      self.functions.push(function);
    }
    for info in &self.types {
      let TypeKind::Method { function, bound } = info.kind else { continue };
      let function = self.functions.get(function as usize).ok_or("Unknown method in type table")?;
      let receiver = function.parameters.first().and_then(|&kind| self.kind(kind));
      if bound && receiver != Some(TypeKind::Record) {
        return Err("Invalid method receiver");
      }
    }
    Ok(())
  }

  fn signature(&self, pc: &mut usize) -> Check<Function> {
    let end = self.code.len();
    let count = self.count(pc, "Truncated function signature", "Invalid parameter count")?;
    let mut parameters = Vec::with_capacity(count);
    for _ in 0..count {
      parameters.push(self.declared(pc, "Invalid parameter type")?);
    }
    let result = self.declared(pc, "Invalid return type")?;
    let size = self.size(pc, end, "Invalid function size")?;
    let start = *pc;
    *pc += size;
    Ok(Function { parameters, result, start, end: *pc, ..Function::default() })
  }

  /// A type that a signature names.
  fn declared(&self, pc: &mut usize, message: &'static str) -> Check<Type> {
    let kind = self.unsigned(pc, self.code.len(), message)?;
    if self.valid_type(kind) { Ok(kind) } else { Err(message) }
  }

  pub(super) fn global_table(&mut self, pc: &mut usize) -> Check {
    self.offset = *pc;
    let count = self.count(pc, "Missing global table", "Invalid global count")?;
    for _ in 0..count {
      let kind = self.declared(pc, "Invalid global type")?;
      self.globals.push(kind);
    }
    Ok(())
  }
}
