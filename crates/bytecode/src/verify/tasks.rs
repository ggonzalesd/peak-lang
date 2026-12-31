//! The instructions of tasks.

use super::TypeKind;
use super::region::{Check, Region, Verifier};
use crate::program::types;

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
      _ => self.expect(region, types::INTEGER, "Invalid pause"),
    }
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
    let Some(function) = unheard.checked_sub(1) else { return Ok(()) };
    let function = self.functions.get(function as usize).ok_or(invalid)?;
    if self.kind(region.result) != Some(TypeKind::Result) || function.parameters != [region.result] {
      return Err(invalid);
    }
    Ok(())
  }
}
