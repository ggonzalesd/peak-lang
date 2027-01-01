//! Locals, globals and captured variables.

use crate::base::{error, internal};
use crate::state::{Checker, Local};
use peak_bytecode::program::{Type, types};
use peak_ir::{Op, Place, Slot, VariableId};
use peak_source::{Result, Span};
use peak_syntax::ast::{Module, Name};

impl<'t> Checker<'t> {
  /// Position in `locals`. The last declaration hides earlier ones with the
  /// same name.
  pub(crate) fn find_local(&self, name: &str) -> Option<usize> {
    let import = match self.declared() {
      Some(_) => None,
      None => self.find_import(name),
    };
    self.locals.iter().rposition(|local| {
      if local.module == self.module {
        return &*local.name == name;
      }
      import.as_ref().is_some_and(|import| {
        local.module == import.module
          && local.variable.is_some_and(|id| self.variables[id as usize].exported)
          && import.name == local.name
      })
    })
  }

  /// A function sees the last declaration before it, or else the first after it.
  pub(crate) fn find_global(&self, name: &str) -> Option<VariableId> {
    let position = self.declared_function()?.position;
    let mut found = None;
    for (id, variable) in self.variables.iter().enumerate() {
      if variable.module != self.module || &*variable.name != name {
        continue;
      }
      if variable.position > position {
        return found.or(Some(id as VariableId));
      }
      found = Some(id as VariableId);
    }
    if found.is_some() {
      return found;
    }
    let import = self.find_import(name)?;
    let exported = self.variables.iter().rposition(|variable| {
      variable.module == import.module && variable.exported && variable.name == import.name
    });
    exported.map(|id| id as VariableId)
  }

  /// A function uses a variable of the top level. Only a function can find one.
  pub(crate) fn use_global(&mut self, variable: VariableId) {
    let next = self.globals.len() as u32;
    let used = &mut self.variables[variable as usize];
    let ty = used.ty;
    if used.global.is_none() {
      used.global = Some(next);
      self.globals.push(variable);
    }
    if let Some(function) = self.active_mut() {
      // The order of a variable is its number.
      if function.needs.is_none_or(|needed| needed < variable) {
        function.needs = Some(variable);
      }
      if ty >= types::FIRST_ENUM {
        function.uses_shared = true;
      }
    }
  }

  pub(crate) fn first_local(&self) -> usize {
    self.frames.last().map_or(0, |frame| frame.base)
  }

  /// Returns the slot in the current function.
  pub(crate) fn add_local(&mut self, mut local: Local) -> Slot {
    local.loop_depth = self.loops.len();
    local.module = self.module;
    self.locals.push(local);
    if let Some(Local { name, declared, .. }) = self.locals.last()
      && declared.line > 0
      && &**name != "_"
    {
      let name = Name { text: name.clone(), span: *declared, after: *declared };
      if self.is_space(&name.text) {
        let message = format!("'{}' is already imported", name.text);
        self.report(*error(name.span, "C202", message));
      }
      self.note_local(&name, self.locals.len() - 1);
    }
    (self.locals.len() - 1 - self.first_local()) as Slot
  }

  /// The field of a variable of the code around an anonymous function.
  pub(crate) fn capture(&mut self, frame: usize, local: usize) -> u32 {
    if frame > 0 && local < self.frames[frame - 1].base {
      self.capture(frame - 1, local);
    }
    let Local { group, loop_depth, shared, .. } = self.locals[local];
    self.escape(group);
    let user = &mut self.frames[frame];
    if let Some(field) = user.captured.iter().position(|&captured| captured == local) {
      return field as u32;
    }
    if let Some(shared) = shared {
      let state = &mut self.boxes[shared as usize];
      state.captured = true;
      // The assignment that comes before it can run again.
      if state.assigned && user.loop_depth > loop_depth {
        state.shared = true;
      }
    }
    user.captured.push(local);
    (user.captured.len() - 1) as u32
  }

  pub(crate) fn is_captured(&self, local: usize) -> bool {
    local < self.first_local()
  }

  /// An unopened box is the record that holds a shared variable.
  pub(crate) fn read_local(&mut self, local: usize, unopened: bool, span: Span) -> Result<()> {
    let Local { ty, shared, variable, .. } = self.locals[local];
    let op = if self.is_captured(local) {
      let frame = self.frames.len().checked_sub(1);
      let frame = frame.ok_or_else(|| internal("a capture without a function"))?;
      Op::Capture { index: self.capture(frame, local), shared, unopened }
    } else {
      let slot = (local - self.first_local()) as Slot;
      Op::Get { place: Place { slot, variable, shared }, unopened }
    };
    self.emit(op, ty, span);
    Ok(())
  }

  /// Stores the top of the stack in a new hidden variable.
  pub(crate) fn store_hidden(&mut self, ty: Type, span: Span) -> Slot {
    let slot = self.add_local(hidden(ty));
    self.emit(Op::Set(Place { slot, variable: None, shared: None }), ty, span);
    slot
  }

  pub(crate) fn read_slot(&mut self, ty: Type, slot: Slot, span: Span) {
    let place = Place { slot, variable: None, shared: None };
    self.emit(Op::Get { place, unopened: false }, ty, span);
  }
}

/// A variable without a name, which the program cannot see.
pub(crate) fn hidden(ty: Type) -> Local {
  Local {
    name: "".into(),
    declared: Span::default(),
    ty,
    group: 0,
    invalid: None,
    fixed: None,
    loop_depth: 0,
    module: Module::Builtin,
    variable: None,
    shared: None,
  }
}

pub(crate) fn binding(name: &Name) -> Result<Local> {
  if &*name.text == "this" {
    let message = "'this' must be the first parameter of an impl function";
    return Err(error(name.span, "C261", message));
  }
  Ok(Local { name: name.text.clone(), declared: name.span, ..hidden(types::EMPTY) })
}

pub(crate) fn fixed_binding(name: &Name, reason: &'static str) -> Result<Local> {
  Ok(Local { fixed: Some(reason), ..binding(name)? })
}
