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

  /// Defines the variables that receive the values of a tuple, which is read
  /// from a hidden variable.
  pub(crate) fn unpack(
    &mut self,
    defining: Defining,
    names: &'t [Name],
    start: Span,
    end: Span,
    ty: Type,
  ) -> Result<()> {
    if !self.is_tuple(ty) || self.members(ty).len() != names.len() {
      let message = format!("Expected a tuple with {} values", names.len());
      return Err(error(end, "C297", message));
    }
    let tuple = Place { slot: self.add_local(hidden(ty)), variable: None, shared: None };
    self.emit(Op::Set(tuple), ty, start);
    for (i, name) in names.iter().enumerate() {
      if &*name.text == "_" {
        continue;
      }
      if names[..i].iter().any(|other| other.text == name.text) {
        return Err(error(name.span, "C206", format!("Duplicate variable '{}'", name.text)));
      }
      let part = self.payload_type(ty, i);
      self.emit(Op::Get { place: tuple, unopened: false }, ty, name.span);
      self.emit(Op::Field(i as u32), part, name.span);
      self.define(defining, name, part, 0)?;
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
    let end = value_end(&declared.value);
    if written != types::EMPTY && ty != written {
      return Err(error(end, "C241", "Wrong initializer type"));
    }
    if ty == types::VOID
      && let Transfer::Value(value) = &declared.value
    {
      return Err(error(value.start, "C292", "void has no value to store"));
    }
    if self.notes.is_some() && !declared.exported {
      self.declared.extend_from_slice(declared.binding.names());
    }
    let defining = Defining { constant: declared.constant, exported: declared.exported, each: false };
    match &declared.binding {
      Binding::One(name) => self.define(defining, name, ty, group),
      Binding::Tuple(names) => {
        self.escape(group);
        self.unpack(defining, names, start, end, ty)
      }
    }
  }
}

pub(crate) fn value_end(value: &Transfer) -> Span {
  match value {
    Transfer::Value(value) => value.after,
    Transfer::Move(name) => name.after,
  }
}
