//! Let, transfers and the variables that they define.

use crate::base::error;
use crate::state::{BoxState, Checker, GroupId, Invalid, Requirement, Variable};
use crate::variables::{binding, hidden};
use peak_bytecode::program::{Type, types};
use peak_ir::{BoxId, Op, Place, Slot, VariableId};
use peak_source::{Result, Span};
use peak_syntax::ast::{Binding, Let, Name, Transfer};

/// The statement that defines a variable.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Defining {
  pub constant: bool,
  pub exported: bool,
  /// A `for` over the items of a value.
  pub each: bool,
}

impl<'t> Checker<'t> {
  /// A value or `move name`, and the group of the record that it gives.
  pub(crate) fn transfer(&mut self, value: &'t Transfer, expected: Type) -> Result<(Type, GroupId)> {
    let name = match value {
      Transfer::Value(value) => return self.expression_value(value, expected),
      Transfer::Move(name) => name,
    };
    let slot = self.movable(name)?;
    let owner = &self.locals[slot];
    let (ty, group, shared) = (owner.ty, owner.group, owner.shared);
    self.note_local(name, slot);
    self.defer_move(group, name);
    // Any later use of an old alias proves that its lifetime overlaps this
    // transfer. This includes readonly aliases and stored bound methods.
    for (i, local) in self.locals.iter_mut().enumerate() {
      if local.group == group {
        local.invalid = Some(if i == slot { Invalid::Moved } else { Invalid::LiveAlias });
      }
    }
    let place = Place { slot: (slot - self.first_local()) as Slot, variable: None, shared };
    self.emit(Op::Move(place), ty, name.span);
    let source = self.new_group(None);
    Ok((self.as_expected(ty, expected, name.after)?, source))
  }

  fn movable(&self, name: &Name) -> Result<usize> {
    let fail = |code, message: String| Err(error(name.span, code, message));
    let text = &name.text;
    let Some(slot) = self.find_local(text) else {
      if self.find_global(text).is_some() {
        return fail("C278", format!("Cannot move the global variable '{text}'"));
      }
      return Err(self.unknown_variable(name));
    };
    if self.is_captured(slot) {
      return fail("C278", format!("Cannot move '{text}' out of the code around this function"));
    }
    let owner = &self.locals[slot];
    if owner.module != self.module {
      return fail("C278", format!("Cannot move '{text}' because it is imported"));
    }
    self.require_live(slot, name.span)?;
    if !self.is_struct(owner.ty) {
      return fail("C277", "Expected a struct variable after 'move'".into());
    }
    if owner.group == 0 || self.groups[owner.group].escaped {
      let problem = fail("C278", format!("Cannot prove exclusive ownership of '{text}'"));
      return problem.map_err(|problem| self.unless_damaged(problem));
    }
    if self.groups[owner.group].loop_depth < self.loops.len() {
      return fail("C279", format!("Cannot move '{text}' from an outer loop scope"));
    }
    if self.locals.iter().take(self.move_floor).any(|local| local.group == owner.group) {
      return fail("C280", format!("Cannot move '{text}' across a pending expression"));
    }
    Ok(slot)
  }

  /// What a move needs from the functions that are checked later.
  fn defer_move(&mut self, group: GroupId, name: &Name) {
    let owner = &self.groups[group];
    let (producer, loans, held) = (owner.producer, owner.loans.clone(), !owner.holders.is_empty());
    if let Some(producer) = producer {
      self.defer(Requirement::Fresh(producer), name.span, name.text.clone());
    }
    for function in loans {
      self.defer(Requirement::Loan(function), name.span, name.text.clone());
    }
    if held {
      self.defer(Requirement::Holders(group), name.span, name.text.clone());
    }
  }

  /// Stores the top of the stack in a new variable.
  pub(crate) fn define(&mut self, defining: Defining, name: &Name, ty: Type, group: GroupId) -> Result<()> {
    let mut local = binding(name)?;
    self.note_task(name, ty);
    if defining.constant {
      local.fixed = Some("it is a constant");
    }
    if defining.each {
      local.fixed = Some("it is a loop variable");
    }
    local.ty = ty;
    local.group = group;
    if self.active.is_none() && self.block_level == 0 {
      let id = self.variables.len() as VariableId;
      self.variables.push(Variable {
        name: local.name.clone(),
        declared: name.span,
        global: None,
        ty,
        order: self.variables.len(),
        position: self.item_position,
        module: self.module,
        constant: defining.constant,
        exported: defining.exported,
      });
      local.variable = Some(id);
    } else if local.fixed.is_none() {
      local.shared = Some(self.boxes.len() as BoxId);
      self.boxes.push(BoxState { value: self.layout(ty), ..BoxState::default() });
    }
    let slot = (self.locals.len() - self.first_local()) as Slot;
    let place = Place { slot, variable: local.variable, shared: local.shared };
    self.emit(Op::Set(place), ty, name.span);
    self.own(group, local.variable);
    self.add_local(local);
    Ok(())
  }

  /// Defines the variables that take the parts of the value on the stack.
  /// `span` is its statement and the value, for the errors.
  pub(crate) fn unpack(
    &mut self,
    defining: Defining,
    binding: &'t Binding,
    span: (Span, Span),
    ty: Type,
  ) -> Result<()> {
    let names = binding.names();
    for (i, name) in names.iter().enumerate().filter(|(_, name)| &*name.text != "_") {
      if names[..i].iter().any(|other| other.text == name.text) {
        return Err(error(name.span, "C206", format!("Duplicate variable '{}'", name.text)));
      }
    }
    self.open_parts(defining, binding, span, ty)
  }

  fn open_parts(
    &mut self,
    defining: Defining,
    binding: &'t Binding,
    (start, end): (Span, Span),
    ty: Type,
  ) -> Result<()> {
    let parts: Vec<(usize, &'t Binding)> = match binding {
      Binding::One(name) => return self.define(defining, name, ty, 0),
      Binding::Tuple(_, parts) => {
        if !self.is_tuple(ty) || self.members(ty).len() != parts.len() {
          let found = self.short_type(ty);
          let message = format!("Expected a tuple with {} values, found {found}", parts.len());
          return Err(error(end, "C297", message));
        }
        parts.iter().enumerate().collect()
      }
      Binding::Fields(_, parts) => {
        if !self.is_struct(ty) || self.is_tuple(ty) {
          let message = format!("Expected a struct or a record with fields, found {}", self.short_type(ty));
          return Err(error(end, "C297", message));
        }
        let parts = parts.iter().map(|(field, part)| Ok((self.member_index(ty, field)?, part)));
        parts.collect::<Result<_>>()?
      }
    };
    // In a hidden variable, to read it once for each part.
    let whole = Place { slot: self.add_local(hidden(ty)), variable: None, shared: None };
    self.emit(Op::Set(whole), ty, start);
    for (index, part) in parts {
      if matches!(part, Binding::One(name) if &*name.text == "_") {
        continue;
      }
      let (taken, span) = (self.payload_type(ty, index), part.span());
      self.emit(Op::Get { place: whole, unopened: false }, ty, span);
      self.emit(Op::Field(index as u32), taken, span);
      self.open_parts(defining, part, (span, span), taken)?;
    }
    Ok(())
  }

  pub(crate) fn declaration(&mut self, declared: &'t Let, start: Span) -> Result<()> {
    if let Binding::One(name) = &declared.binding {
      binding(name)?;
    }
    let written = match &declared.ty {
      Some(ty) => self.value_annotation(ty)?,
      None => types::EMPTY,
    };
    let (ty, group) = self.transfer(&declared.value, written)?;
    let end = value_span(&declared.value);
    if written != types::EMPTY && ty != written {
      return Err(self.mismatch(end, "C241", "Expected", written, ty));
    }
    if let Transfer::Value(value) = &declared.value {
      self.require_value(ty, value.start)?;
    }
    if self.notes.is_some() && !declared.exported && !matches!(declared.binding, Binding::Fields(..)) {
      self.declared.extend(declared.binding.names().into_iter().cloned());
    }
    let defining = Defining { constant: declared.constant, exported: declared.exported, each: false };
    match &declared.binding {
      Binding::One(name) => self.define(defining, name, ty, group),
      several => {
        self.escape(group);
        self.unpack(defining, several, (start, end), ty)
      }
    }
  }
}

pub(crate) fn value_span(value: &Transfer) -> Span {
  match value {
    Transfer::Value(value) => value.whole(),
    Transfer::Move(name) => name.span,
  }
}
