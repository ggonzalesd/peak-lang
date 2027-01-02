//! What every part uses: errors, the current region and the current function.

use peak_bytecode::program::{Type, types};
use peak_ir::{FunctionId, Instruction, Op, Region};
use peak_source::{Diagnostic, Result, Span, clip};

use crate::state::{Active, Checker, Function};

const MESSAGE_BYTES: usize = 255;

/// An error for the user. Every error of the checker is made here.
pub(crate) fn error(span: Span, code: &'static str, message: impl Into<String>) -> Box<Diagnostic> {
  let mut message = message.into();
  let length = clip(&message, MESSAGE_BYTES).len();
  message.truncate(length);
  Diagnostic::new(span, code, message)
}

/// A case that is never reached. It is an error and not a default value.
pub(crate) fn internal(what: &str) -> Box<Diagnostic> {
  error(Span::default(), "C999", format!("Internal error: {what}"))
}

impl<'t> Checker<'t> {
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

  pub(crate) fn add_function(&mut self, function: Function<'t>) -> FunctionId {
    let id = self.next_function();
    self.named_functions.entry(function.name.clone()).or_default().push(id);
    self.functions.push(function);
    id
  }

  /// The functions and the methods with this name, in the order of the program.
  pub(crate) fn functions_named(&self, name: &str) -> &[FunctionId] {
    self.named_functions.get(name).map_or(&[], Vec::as_slice)
  }

  pub(crate) fn next_function(&self) -> FunctionId {
    self.functions.len() as FunctionId
  }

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

  /// Code of a version of a generic function, where a `T` can be `void`. What
  /// the function itself does with one is found with the unknown types.
  pub(crate) fn in_version(&self) -> bool {
    self.declared().is_some_and(|at| self.lookup(at).origin.is_some())
  }

  /// A value that something keeps.
  pub(crate) fn require_value(&self, ty: Type, span: Span) -> Result<()> {
    if ty == types::VOID && !self.in_version() {
      return Err(error(span, "C292", "void has no value to store"));
    }
    Ok(())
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
