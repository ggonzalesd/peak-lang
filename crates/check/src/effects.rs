//! Conditions that depend on functions checked later.

use peak_bytecode::program::{Type, types};
use peak_ir::FunctionId;
use peak_source::{Result, Span};
use peak_syntax::ast::Text;

use crate::base::{error, internal};
use crate::state::{Checker, Deferred, Requirement, Variant};

impl<'t> Checker<'t> {
  pub(crate) fn defer(&mut self, requirement: Requirement, span: Span, name: Text) {
    self.deferred.push(Deferred { requirement, span, name });
  }

  /// Takes the effects of everything that the function reaches. Whether
  /// something changed.
  pub(crate) fn combine_calls(&mut self, function: FunctionId) -> bool {
    let calls = self.combine_direct(function);
    let receivers = self.combine_receivers(function);
    let fresh = self.combine_fresh(function);
    calls || receivers || fresh
  }

  fn combine_direct(&mut self, function: FunctionId) -> bool {
    let mut changed = false;
    for index in 0..self.function(function).calls.len() {
      let called = self.function(function).calls[index];
      let callee = self.function(called);
      let (shared, stores, needs) = (callee.uses_shared, callee.stores_reference, callee.needs);
      let current = self.function_mut(function);
      if (shared && !current.uses_shared) || (stores && !current.stores_reference) {
        current.uses_shared |= shared;
        current.stores_reference |= stores;
        changed = true;
      }
      let Some(needed) = needs else { continue };
      let order = |id: u32| self.variables[id as usize].order;
      if self.function(function).needs.is_none_or(|own| order(own) < order(needed)) {
        self.function_mut(function).needs = Some(needed);
        changed = true;
      }
    }
    changed
  }

  /// An anonymous function writes through the declared one around it.
  fn writer(&self, function: FunctionId) -> FunctionId {
    self.function(function).writes_in.unwrap_or(function)
  }

  fn combine_receivers(&mut self, function: FunctionId) -> bool {
    let mut changed = false;
    let target = self.writer(function);
    for index in 0..self.function(function).receiver_calls.len() {
      let called = self.function(function).receiver_calls[index];
      let owner = self.function(called).owner;
      let fields = if owner < types::FIRST_ENUM { 0 } else { self.members(owner).len() };
      let source = self.writer(called);
      for field in 0..fields {
        let written = self.function(source).writes.get(field) == Some(&true);
        if !written {
          continue;
        }
        if let Some(own) = self.function_mut(target).writes.get_mut(field)
          && !*own
        {
          *own = true;
          changed = true;
        }
      }
    }
    changed
  }

  fn combine_fresh(&mut self, function: FunctionId) -> bool {
    let current = self.function(function);
    let lost =
      current.fresh_result && current.fresh_calls.iter().any(|&called| !self.function(called).fresh_result);
    if lost {
      self.function_mut(function).fresh_result = false;
    }
    lost
  }

  pub(crate) fn satisfied(&self, condition: &Deferred) -> bool {
    match condition.requirement {
      Requirement::Fresh(function) => self.function(function).fresh_result,
      Requirement::Loan(function) => {
        let function = self.function(function);
        !function.uses_shared || !function.stores_reference
      }
      Requirement::Write(function, field) => {
        self.function(self.writer(function)).writes.get(field) != Some(&true)
      }
      Requirement::Copy(function) => !self.function(self.writer(function)).writes.contains(&true),
      Requirement::Globals(function, count) => {
        self.function(function).needs.is_none_or(|needed| self.variables[needed as usize].order < count)
      }
      Requirement::Holders(group) => {
        self.groups[group].holders.iter().all(|&holder| self.variables[holder as usize].global.is_none())
      }
    }
  }

  pub(crate) fn check_deferred(&mut self) {
    // Callees usually come first, so few passes are needed.
    let mut changed = true;
    while changed {
      changed = false;
      for id in 0..self.next_function() {
        changed |= self.combine_calls(id);
      }
      for id in (0..self.next_function()).rev() {
        changed |= self.combine_calls(id);
      }
    }
    for number in std::mem::take(&mut self.large_literals) {
      if number.is_integer {
        self.report(*error(number.span, "C003", "Integer out of range"));
      }
    }
    for condition in std::mem::take(&mut self.deferred) {
      if !self.satisfied(&condition) {
        let problem = self.deferred_error(&condition).unwrap_or_else(|problem| problem);
        self.report(*problem);
      }
    }
  }

  fn deferred_error(&self, condition: &Deferred) -> Result<Box<peak_source::Diagnostic>> {
    let (span, name) = (condition.span, &condition.name);
    Ok(match condition.requirement {
      Requirement::Write(function, field) => {
        let owner = self.function(function).owner;
        if self.is_list(owner) {
          let message = format!("'{name}' can change the list, which is readonly");
          return Ok(error(span, "C272", message));
        }
        let member = self.members(owner).get(field).and_then(|member| member.name.as_deref());
        let member = member.ok_or_else(|| internal("a write of an unknown field"))?;
        let message = format!("Method '{name}' requires write access to '{member}'");
        error(span, "C272", message)
      }
      Requirement::Copy(_) => Self::copy_error(name, span),
      Requirement::Globals(function, _) => {
        let needed = self.function(function).needs.ok_or_else(|| internal("no global needed"))?;
        let variable = &self.variables[needed as usize].name;
        if let Some(decorated) = variable.strip_prefix('@') {
          let owner = decorated.split('.').next().unwrap_or_default();
          let message =
            format!("The decorators of '{owner}' run where the type is, so this has to go after it");
          return Ok(error(span, "C291", message));
        }
        let message = match name.is_empty() {
          false => format!("'{name}' uses '{variable}' before it is initialized"),
          true => format!("This function uses '{variable}' before it is initialized"),
        };
        error(span, "C291", message)
      }
      _ => error(span, "C278", format!("Cannot prove exclusive ownership of '{name}'")),
    })
  }

  /// Every assignment is known now, so decide which captured variables need a
  /// record.
  pub(crate) fn finish_environments(&mut self) {
    for index in 0..self.environments.len() {
      let ty: Type = self.environments[index].ty;
      if self.is_abstract(ty) {
        continue;
      }
      for field in 0..self.members(ty).len() {
        let Some(&Some(id)) = self.environments[index].boxes.get(field) else { continue };
        let state = self.boxes[id as usize];
        if !state.shared {
          continue;
        }
        let record = match state.record {
          Some(record) => record,
          None => {
            let value = Variant { name: Some("value".into()), payload: state.value, ..Variant::default() };
            self.intern_shape(&[value])
          }
        };
        self.boxes[id as usize].record = Some(record);
        self.definition_mut(ty).members[field].payload = record;
      }
    }
  }
}
