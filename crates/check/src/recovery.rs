//! How the checker goes on after an error, to find the next ones.
//!
//! A statement that fails ends there. What it declares stays with an unknown
//! type, and the statements that use it fail without a message of their own.
//! No code is generated after an error, so the instructions can be incomplete.

use peak_bytecode::program::types;
use peak_ir::VariableId;
use peak_source::{Diagnostic, Result, Span};
use peak_syntax::ast::{Binding, ExprKind, Let, Module, Name, Statement, StatementKind, Text};

use crate::state::{Active, Build, Checker, Exits, Invalid, Literal, Scope, Variable};
use crate::statements::bindings::Defining;
use crate::variables::hidden;

/// The errors of a value without a type, such as a loose `None`. A return or
/// an arm that failed could be what gives it.
const UNTYPED: [&str; 4] = ["C239", "C250", "C299", "C316"];

/// The errors of a program, and what is known about them.
#[derive(Debug, Default)]
pub(crate) struct Problems {
  pub found: Vec<Diagnostic>,
  /// Everything that failed, with a message or without it.
  pub count: usize,
  /// `count` when the current function started.
  pub before: usize,
  /// An arm of the current match failed, and it could give the type of the
  /// next ones.
  pub unclear: bool,
  /// The names whose declaration failed.
  pub names: Vec<Text>,
}

/// An error that another one causes. It is never shown.
pub(crate) fn consequence() -> Box<Diagnostic> {
  Diagnostic::new(Span::default(), "", "")
}

/// What has to be the same after a failure as before it.
struct Snapshot {
  region: usize,
  locals: usize,
  loops: usize,
  frames: usize,
  pending: usize,
  active: Option<Active>,
  scope: Scope,
  module: Module,
  move_floor: usize,
  loop_floor: usize,
  closers: usize,
  closer_floor: usize,
  block_level: u32,
  test_depth: u32,
  testing: bool,
  instantiating: u32,
  unclear: bool,
  expected: peak_bytecode::program::Type,
}

impl<'t> Checker<'t> {
  fn snapshot(&self) -> Snapshot {
    Snapshot {
      region: self.region.len(),
      locals: self.locals.len(),
      loops: self.loops.len(),
      frames: self.frames.len(),
      pending: self.pending.len(),
      active: self.active,
      scope: self.scope.clone(),
      module: self.module,
      move_floor: self.move_floor,
      loop_floor: self.loop_floor,
      closers: self.closers.len(),
      closer_floor: self.closer_floor,
      block_level: self.block_level,
      test_depth: self.test_depth,
      testing: self.testing,
      instantiating: self.instantiating,
      unclear: self.problems.unclear,
      expected: self.expected,
    }
  }

  fn restore(&mut self, saved: Snapshot) {
    self.region.truncate(saved.region);
    self.locals.truncate(saved.locals);
    self.loops.truncate(saved.loops);
    self.frames.truncate(saved.frames);
    self.pending.truncate(saved.pending);
    self.active = saved.active;
    self.scope = saved.scope;
    self.module = saved.module;
    self.move_floor = saved.move_floor;
    self.loop_floor = saved.loop_floor;
    self.closers.truncate(saved.closers);
    self.closer_floor = saved.closer_floor;
    self.block_level = saved.block_level;
    self.test_depth = saved.test_depth;
    self.testing = saved.testing;
    self.instantiating = saved.instantiating;
    self.problems.unclear = saved.unclear;
    self.expected = saved.expected;
    self.origin = 0;
    self.literal = Literal::default();
    self.compared = None;
  }

  /// Runs a part of the program that can fail on its own. None if it failed.
  pub(crate) fn attempt<T>(&mut self, part: impl FnOnce(&mut Self) -> Result<T>) -> Option<T> {
    let saved = self.snapshot();
    match part(self) {
      Ok(value) => Some(value),
      Err(problem) => {
        self.restore(saved);
        self.report(*problem);
        None
      }
    }
  }

  pub(crate) fn report(&mut self, problem: Diagnostic) {
    let unclear = self.problems.unclear
      || (self.is_damaged() && self.active().is_some_and(|function| function.build == Build::Lambda));
    let untyped = unclear && UNTYPED.contains(&problem.code);
    self.problems.count += 1;
    // An internal error after another one is a consequence of it.
    let known = self.problems.found.iter().any(|other| {
      (other.span.file, other.span.offset) == (problem.span.file, problem.span.offset)
        || problem.code == "C999"
    });
    let caused = self.problems.names.iter().any(|name| problem.message.contains(&format!("'{name}'")));
    if !problem.code.is_empty() && !known && !caused && !untyped {
      self.problems.found.push(problem);
    }
  }

  /// Something failed in the function being checked, or in main code.
  pub(crate) fn is_damaged(&self) -> bool {
    self.problems.count > self.problems.before
  }

  /// An error that a statement that was not checked could explain.
  pub(crate) fn unless_damaged(&self, problem: Box<Diagnostic>) -> Box<Diagnostic> {
    if self.is_damaged() { consequence() } else { problem }
  }

  /// Fails without a message if the declaration of a function failed.
  pub(crate) fn require_declared(&self, name: &str) -> Result<()> {
    if self.problems.names.iter().any(|failed| &**failed == name) { Err(consequence()) } else { Ok(()) }
  }

  /// Stops if something failed after `count` failures.
  pub(crate) fn stop_after(&self, count: usize) -> Result<()> {
    if self.problems.count > count { Err(consequence()) } else { Ok(()) }
  }

  /// Checks a statement. After an error, the code goes on after it.
  pub(crate) fn guarded_statement(&mut self, statement: &'t Statement) -> Exits {
    if let Some(exits) = self.attempt(|checker| checker.statement(statement)) {
      return exits;
    }
    if let StatementKind::Let(declared) = &statement.kind {
      self.define_failed(declared);
    }
    if let StatementKind::Expression { value, .. } = &statement.kind
      && let ExprKind::Using { name, body: None, .. } = &value.kind
    {
      self.define_unknown(std::slice::from_ref(name), false);
    }
    Exits::FALLS
  }

  /// The variables of a let that failed. The written type is still good.
  fn define_failed(&mut self, declared: &'t Let) {
    if let (Binding::One(name), Some(written)) = (&declared.binding, &declared.ty) {
      let count = self.problems.count;
      let defining =
        Defining { constant: declared.constant, exported: declared.exported, ..Defining::default() };
      let defined = self.attempt(|checker| {
        let ty = checker.value_annotation(written)?;
        checker.define(defining, name, ty, 0)
      });
      if defined.is_some() {
        return;
      }
      self.problems.count = count;
    }
    self.define_unknown(binding_names(&declared.binding), declared.exported);
  }

  /// Variables that nobody can use without failing.
  pub(crate) fn define_unknown<'n>(&mut self, names: impl IntoIterator<Item = &'n Name>, exported: bool) {
    for name in names {
      let mut local = hidden(types::EMPTY);
      local.name = name.text.clone();
      local.declared = name.span;
      local.invalid = Some(Invalid::Unknown);
      if self.active.is_none() && self.block_level == 0 {
        local.variable = Some(self.variables.len() as VariableId);
        self.variables.push(Variable {
          name: name.text.clone(),
          declared: name.span,
          global: None,
          ty: types::EMPTY,
          order: self.variables.len(),
          position: self.item_position,
          module: self.module,
          constant: false,
          exported,
        });
      }
      self.add_local(local);
    }
  }
}

pub(crate) fn binding_names(binding: &Binding) -> &[Name] {
  match binding {
    Binding::One(name) => std::slice::from_ref(name),
    Binding::Tuple(names) => names,
  }
}
