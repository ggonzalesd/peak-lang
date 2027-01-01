//! `readonly fn`: a function that only uses what never changes, so every thread
//! can call it.

use std::collections::HashSet;

use peak_bytecode::program::{Type, types};
use peak_ir::{FunctionId, Instruction, Op};
use peak_source::{Result, Span, clip};

use crate::base::error;
use crate::state::{Checker, Kind};

impl<'t> Checker<'t> {
  /// The same function type, but readonly.
  pub(crate) fn readonly_function(&mut self, ty: Type) -> Type {
    self.intern_view(self.layout(ty), &[true], false)
  }

  /// Whether a function can be used as the other one: the same, or one that
  /// only reads a list that the other could change.
  pub(crate) fn takes_more(&self, function: Type, expected: Type) -> bool {
    let (found, wanted) = (self.layout(function), self.layout(expected));
    if found == wanted {
      return true;
    }
    if self.kind(expected) != Some(Kind::Function) {
      return false;
    }
    let (found, wanted) = (self.members(found), self.members(wanted));
    let (Some((result, takes)), Some((wanted_result, gives))) = (found.split_last(), wanted.split_last())
    else {
      return false;
    };
    let fits = |takes: Type, gives: Type| {
      takes == gives || (self.is_readonly_list(takes) && self.layout(takes) == self.layout(gives))
    };
    result.payload == wanted_result.payload
      && takes.len() == gives.len()
      && takes.iter().zip(gives).all(|(takes, gives)| fits(takes.payload, gives.payload))
  }

  /// Every `readonly fn` is also a `fn`. The other way needs to know which
  /// function the value on the stack is.
  pub(crate) fn function_access(&mut self, expected: Type, span: Span) -> Result<Type> {
    if !self.is_readonly_function(expected) {
      return Ok(expected);
    }
    let Some(&Instruction { op: Op::Closure(function), ty, span, .. }) = self.region.last() else {
      let message =
        "This function could use what changes. Write 'readonly fn' as its type where it comes from";
      return Err(error(span, "C367", message));
    };
    // A value that it keeps is one parameter more than its type says.
    let keeps = self.members(ty).len() == self.function(function).parameters.len();
    self.readonly_functions.push((function, keeps, span));
    Ok(expected)
  }

  /// What each function uses is known now.
  pub(crate) fn check_readonly_functions(&mut self) {
    let mut seen = HashSet::new();
    for (function, keeps, span) in std::mem::take(&mut self.readonly_functions) {
      if self.function(function).is_abstract {
        continue;
      }
      let problem = match self.captured_problem(function, keeps) {
        Ok(None) => self.first_misplaced(function, &mut seen).map(|found| found.map(|(_, message)| message)),
        found => found,
      };
      match problem {
        Ok(None) => {}
        Ok(Some(message)) => {
          let message = format!("This function cannot be a 'readonly fn'. {message}");
          self.report(*error(span, "C367", message));
        }
        Err(problem) => self.report(*problem),
      }
    }
  }

  /// Why a value that the function keeps is not for every thread.
  fn captured_problem(&mut self, function: FunctionId, keeps: bool) -> Result<Option<String>> {
    let Some(&kept) = self.function(function).parameters.first().filter(|_| keeps) else { return Ok(None) };
    let Some(environment) = self.environments.iter().find(|environment| environment.ty == kept).cloned()
    else {
      // The receiver of a method.
      let owner = self.layout(kept);
      return Ok(
        self.kept_problem(owner)?.map(|problem| format!("It is a method of a value, and {problem}")),
      );
    };
    for (index, (name, ty)) in environment.values.iter().enumerate() {
      let name = clip(name, 60);
      let shared = environment.boxes.get(index).copied().flatten();
      if shared.is_some_and(|shared| self.boxes.get(shared as usize).is_some_and(|state| state.shared)) {
        return Ok(Some(format!("It uses '{name}', which is a 'let' that changes")));
      }
      if let Some(problem) = self.kept_problem(*ty)? {
        return Ok(Some(format!("It uses '{name}', and {problem}")));
      }
    }
    Ok(None)
  }

  fn kept_problem(&mut self, ty: Type) -> Result<Option<String>> {
    if ty < types::FIRST_ENUM {
      return Ok(None);
    }
    if let Some(found) = self.changeable(ty, &mut Vec::new()) {
      let text = self.type_text(found);
      let problem = if self.kind(found) == Some(Kind::Function) { "is not readonly" } else { "can change" };
      return Ok(Some(format!("'{}' {problem}", clip(&text, 80))));
    }
    let found = self.stays(ty, &mut HashSet::new())?;
    Ok(found.map(|found| format!("'{}' belongs to its thread", clip(&self.type_text(found), 80))))
  }
}
