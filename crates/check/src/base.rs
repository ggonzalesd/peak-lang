//! What every part uses: errors, the current region and the current function.

use peak_bytecode::program::Type;
use peak_ir::{FunctionId, Instruction, Op, Region};
use peak_source::{Diagnostic, Result, Span, clip};

use crate::state::{Active, Checker, Function};

/// The C keeps its messages in 256 bytes.
const MESSAGE_BYTES: usize = 255;

/// An error for the user. Every error of the checker is made here.
pub(crate) fn error(span: Span, code: &'static str, message: impl Into<String>) -> Box<Diagnostic> {
  let mut message = message.into();
  let length = clip(&message, MESSAGE_BYTES).len();
  message.truncate(length);
  Diagnostic::new(span, code, message)
}

/// The body of a function that is not ported yet.
pub(crate) fn missing(name: &str) -> Box<Diagnostic> {
  error(Span::default(), "C999", format!("'{name}' is not ported yet"))
}

/// A case that the C never reaches. It is an error and not a default value.
pub(crate) fn internal(what: &str) -> Box<Diagnostic> {
  error(Span::default(), "C999", format!("Internal error: {what}"))
}

impl<'t> Checker<'t> {
  /// Appends to the current region and returns the position.
  pub(crate) fn emit(&mut self, op: Op, ty: Type, span: Span) -> usize {
    let ty = self.layout(ty);
    self.region.push(Instruction { span, ty, op });
    self.region.len() - 1
  }

  /// Starts an empty region and returns the current one, for `leave`.
  pub(crate) fn enter(&mut self) -> Region {
    std::mem::take(&mut self.region)
  }

  /// Returns to the outer region and gives the one that was built.
  pub(crate) fn leave(&mut self, outer: Region) -> Region {
    std::mem::replace(&mut self.region, outer)
  }

  /// Builds a region on the side. The instruction that holds it is emitted
  /// afterwards.
  pub(crate) fn nested<T>(&mut self, build: impl FnOnce(&mut Self) -> Result<T>) -> Result<(Region, T)> {
    let outer = self.enter();
    let result = build(self);
    let body = self.leave(outer);
    Ok((body, result?))
  }

  pub(crate) fn function(&self, id: FunctionId) -> &Function<'t> {
    &self.functions[id as usize]
  }

  pub(crate) fn function_mut(&mut self, id: FunctionId) -> &mut Function<'t> {
    &mut self.functions[id as usize]
  }

  /// The number that the next function gets.
  pub(crate) fn next_function(&self) -> FunctionId {
    self.functions.len() as FunctionId
  }

  /// The generic function of a version, or the function itself.
  pub(crate) fn origin_of(&self, id: FunctionId) -> FunctionId {
    self.function(id).origin.unwrap_or(id)
  }

  fn lookup(&self, at: Active) -> &Function<'t> {
    match at {
      Active::Function(id) => &self.functions[id as usize],
      Active::Pending(index) => &self.pending[index],
    }
  }

  fn lookup_mut(&mut self, at: Active) -> &mut Function<'t> {
    match at {
      Active::Function(id) => &mut self.functions[id as usize],
      Active::Pending(index) => &mut self.pending[index],
    }
  }

  /// The function being checked. None in main code.
  pub(crate) fn active(&self) -> Option<&Function<'t>> {
    self.active.map(|at| self.lookup(at))
  }

  pub(crate) fn active_mut(&mut self) -> Option<&mut Function<'t>> {
    self.active.map(|at| self.lookup_mut(at))
  }

  /// The declared function around the current code. None in main code.
  pub(crate) fn declared(&self) -> Option<Active> {
    let mut at = self.active;
    while let Some(current) = at {
      let function = self.lookup(current);
      if function.build != crate::state::Build::Lambda {
        break;
      }
      at = function.outer;
    }
    at
  }

  pub(crate) fn declared_function(&self) -> Option<&Function<'t>> {
    self.declared().map(|at| self.lookup(at))
  }

  /// Records that the current method writes a field of its receiver. An
  /// anonymous function writes for the declared function around it.
  pub(crate) fn mark_write(&mut self, field: usize) {
    let target = match self.active() {
      Some(function) => function.writes_in.map(Active::Function).or(self.active),
      None => None,
    };
    if let Some(target) = target
      && let Some(written) = self.lookup_mut(target).writes.get_mut(field)
    {
      *written = true;
    }
  }
}
