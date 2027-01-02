//! The instructions of tasks.

use super::TypeKind;
use super::region::{Check, FALLTHROUGH, RETURNED, Region, Verifier};
use crate::program::{Type, types};

impl Verifier<'_> {
  pub(super) fn task(&mut self, region: &mut Region, op: u8) -> Check {
    match op {
      b'b' => self.begin_task(region),
      b'l' => {
        let task = self.pop(region, "Expected a task")?;
        if self.kind(task) != Some(TypeKind::Task) {
          return Err("Expected a task");
        }
        let result = self.member(task, 0).ok_or("Expected a task")?;
        self.push(result);
        Ok(())
      }
      b',' => self.task_step(region),
      b'\'' => self.cancel(region),
      _ => self.expect(region, types::INTEGER, "Invalid pause"),
    }
  }

  fn task_step(&mut self, region: &mut Region) -> Check {
    let invalid = "Invalid task instruction";
    match self.operand(region, invalid)? {
      0 => {
        let task = self.pop(region, "Expected a task")?;
        self.push(task);
        if self.kind(task) == Some(TypeKind::Task) { Ok(()) } else { Err("Expected a task") }
      }
      1 | 22 | 23 => Ok(()),
      2 => {
        let option = self.operand(region, invalid)?;
        let task = self.pop(region, "Expected a task")?;
        let same = self.member(task, 0).is_some() && self.member(task, 0) == self.member(option, 0);
        if !same || self.kind(task) != Some(TypeKind::Task) || self.kind(option) != Some(TypeKind::Option) {
          return Err(invalid);
        }
        self.push(option);
        Ok(())
      }
      3 => {
        region.exits = (region.exits & !FALLTHROUGH) | RETURNED;
        Ok(())
      }
      4 => {
        let task = self.operand(region, invalid)?;
        if self.kind(task) != Some(TypeKind::Task) {
          return Err(invalid);
        }
        self.push(task);
        Ok(())
      }
      5 => {
        let unheard = self.operand(region, invalid)?;
        let result = self.pop(region, invalid)?;
        let task = self.pop(region, invalid)?;
        if self.kind(task) != Some(TypeKind::Task) || self.member(task, 0) != Some(result) {
          return Err(invalid);
        }
        self.unheard(unheard, result, invalid)?;
        self.push(types::BOOLEAN);
        Ok(())
      }
      6 | 7 => {
        for element in [types::U8, types::TEXT, types::INTEGER] {
          let list = self.pop(region, invalid)?;
          if self.kind(list) != Some(TypeKind::List) || self.member(list, 0) != Some(element) {
            return Err(invalid);
          }
        }
        self.expect(region, types::TEXT, invalid)?;
        self.push(types::VOID);
        Ok(())
      }
      8 => {
        // Only the main code has no result.
        if region.result != types::EMPTY {
          return Err(invalid);
        }
        self.expect(region, types::INTEGER, invalid)?;
        region.exits = (region.exits & !FALLTHROUGH) | RETURNED;
        Ok(())
      }
      20 => self.launch(region),
      21 => {
        let list = self.pop(region, invalid)?;
        self.push(list);
        let valid = self.kind(list).is_some_and(|kind| kind.is_list() || kind == TypeKind::Record);
        if valid { Ok(()) } else { Err(invalid) }
      }
      27 | 28 => {
        let value = self.pop(region, invalid)?;
        self.push(value);
        Ok(())
      }
      24 => self.cell_step(region),
      25 => {
        self.push(types::INTEGER);
        Ok(())
      }
      26 => self.foreign(region),
      step => self.generator_step(region, step),
    }
  }

  /// Takes the arguments of a function, and gives a `Result` with what it
  /// returns or with why it did not.
  fn launch(&mut self, region: &mut Region) -> Check {
    let invalid = "Invalid parallel call";
    let given = self.operand(region, invalid)?;
    let function = self.operand(region, invalid)?;
    let function = self.functions.get(function as usize).ok_or(invalid)?;
    let (parameters, result) = (function.parameters.clone(), function.result);
    for &parameter in parameters.iter().rev() {
      self.expect(region, parameter, invalid)?;
    }
    if self.kind(given) != Some(TypeKind::Result) || self.member(given, 0) != Some(result) {
      return Err(invalid);
    }
    self.push(given);
    Ok(())
  }

  /// A cell of `T` is a record whose first field is an `Option<T>`.
  fn cell_step(&mut self, region: &mut Region) -> Check {
    let invalid = "Invalid shared value";
    let step = self.operand(region, invalid)?;
    let given = self.operand(region, invalid)?;
    if let 0 | 1 | 13 | 14 = step {
      let (_, value) = self.cell_types(given).ok_or(invalid)?;
      match step {
        0 => self.expect(region, types::INTEGER, invalid)?,
        1 => self.expect(region, value, invalid)?,
        _ => {}
      }
      self.push(given);
      return Ok(());
    }
    let numbers = match step {
      4 | 15 | 16 | 17 => 1,
      10 => 3,
      _ => 0,
    };
    for _ in 0..numbers {
      self.expect(region, types::INTEGER, invalid)?;
    }
    let taken = if let 2 | 7 | 17 | 18 | 23 | 24 = step { Some(self.pop(region, invalid)?) } else { None };
    if step == 17 {
      self.expect(region, types::INTEGER, invalid)?;
      self.expect(region, types::INTEGER, invalid)?;
    }
    let cell = self.pop(region, invalid)?;
    let (option, value) = self.cell_types(cell).ok_or(invalid)?;
    let right = match step {
      2 => taken == Some(value) && given == types::BOOLEAN,
      24 => taken == Some(value) && given == types::INTEGER,
      7 | 18 => taken == Some(value) && given == types::VOID,
      17 => taken == Some(option) && given == types::BOOLEAN,
      3 | 6 | 8 | 16 | 19 => given == option,
      4 => {
        self.kind(given) == Some(TypeKind::Result)
          && self.member(given, 0) == Some(option)
          && self.member(given, 1) == Some(types::INTEGER)
      }
      9 => self.kind(given) == Some(TypeKind::List) && self.member(given, 0) == Some(value),
      10 | 15 | 20 => given == types::INTEGER,
      23 => taken.is_some_and(|other| self.cell_types(other).is_some()) && given == types::VOID,
      5 | 11 | 12 | 21 | 22 => given == types::VOID,
      _ => false,
    };
    if !right {
      return Err(invalid);
    }
    self.push(given);
    Ok(())
  }

  /// The `Option` in a cell, and what it has.
  fn cell_types(&self, cell: Type) -> Option<(Type, Type)> {
    let option = self.member(cell, 0).filter(|_| self.kind(cell) == Some(TypeKind::Record))?;
    let value = self.member(option, 0).filter(|_| self.kind(option) == Some(TypeKind::Option))?;
    Some((option, value))
  }

  /// The function that shows an error, plus one.
  fn unheard(&self, number: u32, result: Type, invalid: &'static str) -> Check {
    let Some(function) = number.checked_sub(1) else { return Ok(()) };
    let function = self.functions.get(function as usize).ok_or(invalid)?;
    if self.kind(result) != Some(TypeKind::Result) || function.parameters != [result] {
      return Err(invalid);
    }
    Ok(())
  }

  /// From `Task<R>` and `R` to `Task<Option<R>>`.
  fn cancel(&mut self, region: &mut Region) -> Check {
    let invalid = "Invalid cancellation";
    let given = self.operand(region, invalid)?;
    let error = self.pop(region, invalid)?;
    let task = self.pop(region, invalid)?;
    let option = self.member(given, 0).filter(|_| self.kind(given) == Some(TypeKind::Task)).ok_or(invalid)?;
    if self.kind(task) != Some(TypeKind::Task)
      || self.member(task, 0) != Some(error)
      || self.kind(option) != Some(TypeKind::Option)
      || self.member(option, 0) != Some(error)
    {
      return Err(invalid);
    }
    self.push(given);
    Ok(())
  }

  /// It goes first, so the task only takes the parameters. Then the body
  /// returns what the task gives.
  fn begin_task(&mut self, region: &mut Region) -> Check {
    let invalid = "Invalid start of a task";
    if region.level == 0 || region.pc != self.entry + 1 || self.kind(region.result) != Some(TypeKind::Task) {
      return Err(invalid);
    }
    region.result = self.member(region.result, 0).ok_or(invalid)?;
    let unheard = self.operand(region, invalid)?;
    self.unheard(unheard, region.result, invalid)
  }
}
