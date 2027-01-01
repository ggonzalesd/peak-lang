//! The instructions of generators.

use super::TypeKind;
use super::region::{Check, Region, Verifier};
use crate::program::{Type, types};

impl Verifier<'_> {
  pub(super) fn generator_step(&mut self, region: &mut Region, step: u32) -> Check {
    let invalid = "Invalid task instruction";
    match step {
      step @ (9 | 10 | 16 | 17) => {
        // The function gives a struct with only the task, whose body returns
        // the last value of the loop, and maybe the task of the output.
        let first = region.level != 0 && region.pc == self.entry + 2;
        let given = self.info(region.result).filter(|info| info.kind == TypeKind::Record);
        let members = given.map(|info| info.members.clone()).unwrap_or_default();
        let (task, output) = match *members {
          [task] if step < 16 => (task, None),
          [task, output] if step >= 16 => (task, Some(output)),
          _ => return Err(invalid),
        };
        if let Some(output) = output {
          let task = Some(output).filter(|&output| self.kind(output) == Some(TypeKind::Task));
          self.output = Some(task.and_then(|task| self.member(task, 0)).ok_or(invalid)?);
        }
        if !first {
          return Err(invalid);
        }
        region.result = self.generated(task).ok_or(invalid)?;
        Ok(())
      }
      18 => {
        let output = self.output.ok_or(invalid)?;
        self.expect(region, output, invalid)
      }
      19 => {
        let option = self.operand(region, invalid)?;
        let task = self.pop(region, invalid)?;
        let same = self.member(task, 0).is_some() && self.member(task, 0) == self.member(option, 0);
        if !same || self.kind(task) != Some(TypeKind::Task) || self.kind(option) != Some(TypeKind::Option) {
          return Err(invalid);
        }
        self.push(option);
        Ok(())
      }
      11 => {
        let item = self.pop(region, invalid)?;
        if self.kind(region.result) != Some(TypeKind::Option) || self.member(region.result, 0) != Some(item) {
          return Err(invalid);
        }
        self.push(types::BOOLEAN);
        Ok(())
      }
      step @ 12..=15 => {
        let task = self.pop(region, invalid)?;
        let option = self.generated(task).ok_or(invalid)?;
        self.push(match step {
          12 => option,
          13 => types::VOID,
          _ => task,
        });
        Ok(())
      }
      _ => Err(invalid),
    }
  }

  /// The `Option<T>` of a `Task<Option<T>>`.
  fn generated(&self, task: Type) -> Option<Type> {
    let option = self.member(task, 0).filter(|_| self.kind(task) == Some(TypeKind::Task))?;
    (self.kind(option) == Some(TypeKind::Option)).then_some(option)
  }
}
