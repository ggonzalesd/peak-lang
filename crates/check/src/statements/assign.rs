//! Assignments to variables and fields.

use crate::base::{error, internal};
use crate::expressions::member::is_position;
use crate::recovery::consequence;
use crate::state::{Checker, Invalid};
use crate::statements::bindings::value_span;
use peak_bytecode::program::{Type, types};
use peak_ir::{BoxId, Holder, Op, Place, Slot, VariableId};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{BinaryOperator, Expr, ExprKind, Name, Transfer};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Assignment<'t> {
  pub target: &'t Expr,
  pub operator: Option<BinaryOperator>,
  pub mark: Span,
  pub value: &'t Transfer,
}

#[derive(Clone, Copy)]
enum Target {
  Global(VariableId),
  Local(usize),
}

impl<'t> Checker<'t> {
  pub(crate) fn assign_field(&mut self, node: Assignment<'t>) -> Result<()> {
    let ExprKind::Member { left, name, .. } = &node.target.kind else {
      return Err(internal("not a field"));
    };
    let owner = self.expected_expression(left, types::EMPTY)?;
    if !self.is_struct(owner) {
      return Err(error(name.span, "C270", "Expected a struct before the field"));
    }
    if self.is_tuple(owner) {
      return Err(error(name.span, "C271", "The values of a tuple cannot change"));
    }
    if is_position(name) {
      return Err(error(name.span, "C270", "Expected a tuple before the position"));
    }
    let index = self.member_index(owner, name)?;
    let field = self.members(owner)[index].clone();
    let view = self.definition(owner);
    let frozen = view.frozen.get(index).copied() == Some(true);
    if view.tracking_receiver {
      self.mark_write(index);
    }
    if frozen && let Some(problem) = self.twin_problem(name.span) {
      return Err(problem);
    }
    if field.readonly || frozen {
      let text = field.name.as_deref().unwrap_or("");
      let definition = self.definition(owner);
      let message = match (definition.is_record, definition.is_parallel && !definition.is_extern) {
        (true, _) if definition.name.is_none() => {
          format!("'{text}' cannot change, because an anonymous record never changes")
        }
        (true, _) => format!("'{text}' cannot change, because '{}' is a record", self.type_text(owner)),
        (_, true) => format!("'{text}' cannot change, because '{}' is parallel", self.type_text(owner)),
        _ => format!("Cannot assign to readonly field '{text}'"),
      };
      return Err(error(name.span, "C271", message));
    }
    let value = match node.operator {
      Some(operator) => {
        self.reread_field(node.target, left, owner, field.payload, index, name)?;
        let value = self.compound_value(field.payload, operator, node)?;
        self.escape(self.origin);
        value
      }
      None => {
        let (value, source) = self.transfer(node.value, field.payload)?;
        self.escape(source);
        value
      }
    };
    if value != field.payload {
      let text = field.name.as_deref().unwrap_or("");
      return Err(self.wrong_field(value_span(node.value), text, field.payload, value));
    }
    if value >= types::FIRST_ENUM
      && let Some(function) = self.active_mut()
    {
      function.stores_reference = true;
    }
    self.emit(Op::SetField(index as u32), types::EMPTY, name.span);
    Ok(())
  }

  /// Puts the value of the field on the stack for `+=` and the like.
  fn reread_field(
    &mut self,
    target: &'t Expr,
    left: &'t Expr,
    owner: Type,
    payload: Type,
    index: usize,
    name: &Name,
  ) -> Result<()> {
    let mut root = left;
    while let ExprKind::Member { left, .. } = &root.kind {
      root = left;
    }
    if matches!(root.kind, ExprKind::Name { .. }) {
      // Reading variables and fields twice is safe, and keeps the struct
      // eligible for local storage.
      self.expression(target)?;
    } else {
      // A position can call functions, so evaluate the path once.
      self.emit(Op::Duplicate, owner, name.span);
      self.emit(Op::Field(index as u32), payload, name.span);
    }
    Ok(())
  }

  /// The result of `a += b`, with `a` already on the stack.
  pub(crate) fn compound_value(
    &mut self,
    left: Type,
    operator: BinaryOperator,
    node: Assignment<'t>,
  ) -> Result<Type> {
    let Transfer::Value(value) = node.value else {
      return Err(internal("an operator with a move"));
    };
    self.compound(left, operator, value, node.mark)
  }

  pub(crate) fn assign_variable(&mut self, node: Assignment<'t>) -> Result<()> {
    let ExprKind::Name { name, .. } = &node.target.kind else {
      return Err(internal("not a variable"));
    };
    let target = self.assigned_target(name)?;
    let (ty, depth, shared) = match target {
      Target::Global(id) => (self.variables[id as usize].ty, 0, None),
      Target::Local(slot) => {
        let local = &self.locals[slot];
        (local.ty, local.loop_depth, local.shared)
      }
    };
    // An arm or a loop body may run any number of times, including none.
    let uncertain = match target {
      Target::Local(slot) => slot < self.move_floor || depth < self.loops.len(),
      Target::Global(_) => false,
    };
    if let Target::Local(slot) = target {
      if uncertain {
        self.require_live(slot, name.span)?;
      }
      if let Some(shared) = shared {
        self.box_target(slot, shared, name.span)?;
      }
    }
    let (value, source) = match node.operator {
      Some(operator) => {
        self.expression(node.target)?;
        let value = self.compound_value(ty, operator, node)?;
        (value, if self.is_struct(ty) { self.origin } else { 0 })
      }
      None => self.transfer(node.value, ty)?,
    };
    if value != ty {
      let start = format!("Variable '{}' is", clip(&name.text, 60));
      return Err(self.mismatch(value_span(node.value), "C288", &start, ty, value));
    }
    match target {
      Target::Global(id) => {
        self.assign_global(id, ty, source, name.span);
        Ok(())
      }
      Target::Local(slot) => {
        self.assign_local(slot, source, uncertain, name.span);
        Ok(())
      }
    }
  }

  /// The variable that a name means, if it can be reassigned.
  fn assigned_target(&self, name: &Name) -> Result<Target> {
    let target = match self.find_local(&name.text) {
      Some(slot) => match self.locals[slot].variable {
        Some(id) if self.is_captured(slot) => Target::Global(id),
        _ => Target::Local(slot),
      },
      None => match self.find_global(&name.text) {
        Some(id) => Target::Global(id),
        None => {
          return Err(self.unknown_variable(name));
        }
      },
    };
    match target {
      Target::Global(id) => self.note_global(name, id),
      Target::Local(slot) => self.note_local(name, slot),
    }
    let (mut fixed, module) = match target {
      Target::Global(id) => {
        self.require_known(id)?;
        let variable = &self.variables[id as usize];
        (variable.constant.then_some("it is a constant"), variable.module)
      }
      Target::Local(slot) => {
        let local = &self.locals[slot];
        if local.invalid == Some(Invalid::Unknown) {
          return Err(consequence());
        }
        (local.fixed, local.module)
      }
    };
    if module != self.module {
      fixed = Some("it is imported");
    }
    if let Some(fixed) = fixed {
      let message = format!("Cannot reassign '{}' because {fixed}", name.text);
      return Err(error(name.span, "C289", message));
    }
    Ok(target)
  }

  /// Goes before the value, in case the variable ends up being shared.
  fn box_target(&mut self, slot: usize, shared: BoxId, span: Span) -> Result<()> {
    let holder = if self.is_captured(slot) {
      let frame = self.frames.len().checked_sub(1);
      let frame = frame.ok_or_else(|| internal("a capture without a function"))?;
      Holder::Captured(self.capture(frame, slot))
    } else {
      Holder::Slot((slot - self.first_local()) as Slot)
    };
    self.emit(Op::Box { holder, shared }, types::EMPTY, span);
    Ok(())
  }

  fn assign_global(&mut self, id: VariableId, ty: Type, source: usize, span: Span) {
    self.use_global(id);
    if ty >= types::FIRST_ENUM
      && let Some(function) = self.active_mut()
    {
      function.stores_reference = true;
    }
    self.escape(source);
    self.emit(Op::Assign(Place { slot: 0, variable: Some(id), shared: None }), ty, span);
  }

  fn assign_local(&mut self, slot: usize, mut source: usize, mut uncertain: bool, span: Span) {
    let local = &self.locals[slot];
    let (ty, variable, shared, group) = (local.ty, local.variable, local.shared, local.group);
    // A captured variable is shared, so the backend ignores its slot.
    let place = Place { slot: (slot as Slot).wrapping_sub(self.first_local() as Slot), variable, shared };
    self.emit(Op::Assign(place), ty, span);
    if let Some(shared) = shared {
      let state = &mut self.boxes[shared as usize];
      state.assigned = true;
      if state.captured {
        // The function that captured it can keep or change the new value.
        state.shared = true;
        uncertain = true;
      }
    }
    self.own(source, variable);
    if uncertain {
      self.escape(group);
      self.escape(source);
      source = 0;
    }
    let local = &mut self.locals[slot];
    local.group = source;
    local.invalid = None;
  }

  pub(crate) fn assignment(&mut self, node: Assignment<'t>) -> Result<()> {
    let mut root = node.target;
    while let ExprKind::Member { left, .. } | ExprKind::Index { left, .. } | ExprKind::Unwrap { left } =
      &root.kind
    {
      root = left;
    }
    if !matches!(root.kind, ExprKind::Name { .. }) || matches!(node.target.kind, ExprKind::Unwrap { .. }) {
      return Err(error(node.mark, "C294", "Cannot assign to this expression"));
    }
    match node.target.kind {
      ExprKind::Member { .. } => self.assign_field(node),
      ExprKind::Index { .. } => self.assign_index(node),
      _ => self.assign_variable(node),
    }
  }
}
