//! Parallel functions: the task that waits for the other thread, the body that
//! runs there, and what can cross between both.

use std::collections::HashSet;

use peak_bytecode::program::{FAILURE_TAG, SUCCESS_TAG, Type, types};
use peak_ir::{FunctionId, Instruction, Op, VariantCase};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{ItemKind, Module};

use crate::base::{error, internal};
use crate::functions::lookup::Method;
use crate::state::{Build, Checker, Kind, Node, Scope};
use crate::types::TASK_ERROR;
use crate::variables::hidden;
use crate::warnings::is_library;

impl<'t> Checker<'t> {
  /// The function with the written body. It takes the place of the other one,
  /// whose code only waits for it.
  pub(crate) fn parallel_body(&mut self, outside: FunctionId, node: Node<'t>) -> Result<FunctionId> {
    self.module = self.function(outside).module;
    let source = self.function(outside);
    let result = self.body_result(source);
    let mut body = source.clone();
    body.result = result;
    body.is_async = false;
    body.build = Build::Body;
    body.contract = None;
    body.defaults = Vec::new();
    let (parameters, scope) = (source.parameters.clone(), source.scope.clone());
    let change = self.task_error_change(outside, node)?;
    self.check_crossing(node, &parameters, result, &scope)?;
    let id = self.add_function(body);
    self.function_mut(outside).calls.push(id);
    self.bodies.push((id, outside));
    self.start_body(outside, self.function(outside).scope.clone());
    self.launch(id, &parameters, result, change, node.name.span)?;
    self.finish_body(outside);
    Ok(id)
  }

  /// How the error of the function takes what the other thread can tell.
  fn task_error_change(&mut self, function: FunctionId, node: Node<'t>) -> Result<Method> {
    let result = self.body_result(self.function(function));
    let Some(written) = &node.error else {
      let message = "A parallel function can always fail, so it needs '! TaskError', or an error with \
        'From<TaskError>'";
      return Err(error(node.name.span, "C344", message));
    };
    let failure = self.payload_type(result, FAILURE_TAG as usize);
    self.find_from(TASK_ERROR, failure)?.ok_or_else(|| {
      let name = self.type_text(failure);
      let message = format!("This function is parallel, so it needs 'impl From<TaskError> for {name}'");
      error(written.name.span, "C344", clip(&message, 240))
    })
  }

  /// Waits for the other thread. `change` makes the error of the function.
  fn launch(
    &mut self,
    body: FunctionId,
    parameters: &[Type],
    result: Type,
    change: Method,
    span: Span,
  ) -> Result<()> {
    self.begin_task(result, span);
    for (slot, &ty) in parameters.iter().enumerate() {
      self.add_local(hidden(ty));
      self.read_slot(ty, slot as u32, span);
    }
    let given = self.standard_enum(Kind::Result, result, TASK_ERROR, span)?;
    self.emit(Op::Launch(body), given, span);
    let good = self.add_local(hidden(result));
    let bad = self.add_local(hidden(TASK_ERROR));
    let (finished, ()) = self.nested(|checker| {
      checker.read_slot(result, good, span);
      Ok(())
    })?;
    let (stopped, ()) = self.nested(|checker| {
      checker.read_slot(TASK_ERROR, bad, span);
      checker.call_method(change, types::EMPTY, span)?;
      checker.construct(result, FAILURE_TAG, span);
      Ok(())
    })?;
    let cases = vec![
      VariantCase { tag: SUCCESS_TAG, slot: Some(good), body: finished },
      VariantCase { tag: FAILURE_TAG, slot: Some(bad), body: stopped },
    ];
    self.emit(Op::Match(cases), result, span);
    self.emit(Op::Return, types::EMPTY, span);
    Ok(())
  }

  /// Both threads have what the function takes, so it cannot change. Only who
  /// waits has the result, because the other thread is over.
  fn check_crossing(
    &mut self,
    node: Node<'t>,
    parameters: &[Type],
    result: Type,
    scope: &Scope,
  ) -> Result<()> {
    let first = usize::from(node.parameters.first().is_some_and(|parameter| parameter.ty.is_none()));
    for (index, &ty) in parameters.iter().enumerate() {
      let parameter = node.parameters.get(index);
      let span = match parameter.and_then(|parameter| parameter.ty.as_ref()) {
        Some(written) if index >= first => written.name.span,
        _ => node.name.span,
      };
      self.require_crossing(ty, span)?;
      self.require_shareable(ty, scope, index < first, span)?;
    }
    let written = node.result.as_ref().map_or(node.name.span, |written| written.name.span);
    self.require_crossing(result, written)
  }

  fn require_shareable(&self, ty: Type, scope: &Scope, is_this: bool, span: Span) -> Result<()> {
    if let Some(open) = self.open_parameter(ty, scope, &mut Vec::new()) {
      let name = self.type_text(open);
      let name = clip(&name, 60);
      let message = format!(
        "'{name}' could be a type that changes, and two threads would have it. Write \
        <readonly {name}>"
      );
      return Err(error(span, "C345", message));
    }
    let Some(found) = self.changeable(ty, &mut Vec::new()) else { return Ok(()) };
    let text = self.type_text(found);
    let advice = match is_this {
      true => format!(". Make it a record, or use 'readonly impl readonly {}'", clip(&text, 60)),
      false => self.advice(found),
    };
    let message = format!("'{}' can change, and two threads would have it{advice}", clip(&text, 80));
    Err(error(span, "C345", clip(&message, 240)))
  }

  /// The type parameter inside that also takes types that change. A generic
  /// record already checks each of its versions.
  fn open_parameter(&self, ty: Type, scope: &Scope, seen: &mut Vec<Type>) -> Option<Type> {
    if ty < types::FIRST_ENUM || seen.contains(&ty) || self.is_readonly(ty) {
      return None;
    }
    seen.push(ty);
    match self.kind(ty) {
      Some(Kind::Parameter) => {
        return (!scope.iter().any(|entry| entry.ty == ty && entry.is_readonly)).then_some(ty);
      }
      Some(Kind::Function) => return None,
      _ if self.never_changes(ty) => return None,
      _ => {}
    }
    self.members(ty).iter().find_map(|member| {
      let mut parts = member.parts.iter().copied().chain([member.payload]);
      parts.find_map(|part| self.open_parameter(part, scope, seen))
    })
  }

  /// Every `impl` is complete now, so what has a `close` is known.
  pub(crate) fn check_parallel_structs(&mut self) {
    let tree = self.tree;
    for (module, script) in tree.scripts.iter().enumerate() {
      self.module = Module::File(module as u32);
      for item in &script.items {
        let ItemKind::Type(definition) = &item.kind else { continue };
        if !definition.is_parallel || definition.is_extern {
          continue;
        }
        self.attempt(|checker| {
          let this = checker.declared_type(definition)?;
          for (member, field) in definition.members.iter().zip(checker.members(this).to_vec()) {
            let span = member.ty.as_ref().map_or(member.name.span, |written| written.name.span);
            checker.require_crossing(field.payload, span)?;
          }
          checker.check_record(definition, this).map_or(Ok(()), Err)
        });
      }
    }
    self.module = Module::File(tree.scripts.len() as u32);
  }

  pub(crate) fn require_crossing(&mut self, ty: Type, span: Span) -> Result<()> {
    let Some(found) = self.stays(ty, &mut HashSet::new())? else { return Ok(()) };
    let text = self.type_text(found);
    let reason = match self.kind(found) {
      Some(Kind::Function | Kind::Method { .. }) => "a function can use variables of its thread",
      Some(Kind::Task) => "a task belongs to its event loop",
      _ if self.is_pointer(found) => {
        "a struct of C belongs to its event loop, if it is not 'parallel struct'"
      }
      _ if self.is_type_map(found) => "it can have values of any type",
      _ => "what has 'close' belongs to its event loop",
    };
    let message = format!("'{}' cannot go to another thread: {reason}", clip(&text, 120));
    Err(error(span, "C345", message))
  }

  /// The type inside that cannot leave its thread, if there is one.
  pub(crate) fn stays(&mut self, ty: Type, seen: &mut HashSet<Type>) -> Result<Option<Type>> {
    if ty < types::FIRST_ENUM || !seen.insert(ty) {
      return Ok(None);
    }
    match self.kind(ty) {
      Some(Kind::Parameter) | None => return Ok(None),
      Some(Kind::Function) if self.is_readonly_function(ty) => return Ok(None),
      Some(Kind::Function | Kind::Method { .. } | Kind::Task) => return Ok(Some(ty)),
      _ => {}
    }
    if self.is_type_map(ty) {
      return Ok(Some(ty));
    }
    if self.is_pointer(ty) {
      // Who wrote `parallel` also answers for when it closes.
      return Ok((!self.definition(self.layout(ty)).is_parallel).then_some(ty));
    }
    if self.is_named(ty) && !self.definition(self.layout(ty)).is_parallel {
      for interface in ["Close", "AsyncClose"] {
        if !self.operator_methods(ty, interface)?.is_empty() {
          return Ok(Some(ty));
        }
      }
    }
    for member in self.members(ty).to_vec() {
      for part in member.parts.into_iter().chain([member.payload]) {
        if let Some(found) = self.stays(part, seen)? {
          return Ok(Some(found));
        }
      }
    }
    Ok(None)
  }

  /// Looks for what belongs to the main thread in all that a parallel function
  /// can reach.
  pub(crate) fn check_parallel(&mut self) {
    for (body, _) in self.bodies.clone() {
      if self.function(body).is_abstract {
        continue;
      }
      match self.first_misplaced(body, &mut HashSet::new()) {
        Ok(None) => {}
        Ok(Some((span, message))) => {
          let name = self.function(body).name.clone();
          let message = format!("{message}, and '{}' is parallel", clip(&name, 60));
          self.report(*error(span, "C346", message));
        }
        Err(problem) => self.report(*problem),
      }
    }
  }

  /// What a function, or another one that it reaches, uses of the main thread.
  /// It does not look again at the ones in `seen`.
  pub(crate) fn first_misplaced(
    &mut self,
    function: FunctionId,
    seen: &mut HashSet<FunctionId>,
  ) -> Result<Option<(Span, String)>> {
    let mut left = if seen.insert(function) { vec![function] } else { Vec::new() };
    while let Some(function) = left.pop() {
      let code = std::mem::take(&mut self.function_mut(function).body);
      let mut called = Vec::new();
      let found = self.misplaced(&code, &mut called);
      self.function_mut(function).body = code;
      if let Some(found) = found? {
        return Ok(Some(found));
      }
      left.extend(called.into_iter().filter(|&function| seen.insert(function)));
    }
    Ok(None)
  }

  /// What the code uses of the main thread, and the functions that it names.
  fn misplaced(
    &mut self,
    code: &[Instruction],
    called: &mut Vec<FunctionId>,
  ) -> Result<Option<(Span, String)>> {
    let mut regions = vec![code];
    while let Some(region) = regions.pop() {
      for instruction in region {
        match &instruction.op {
          // Another parallel function looks at its own code.
          Op::Launch(_) => {}
          Op::Call(function) | Op::Closure(function) => called.push(*function),
          Op::Method => {
            if let Some(Kind::Method { function, .. }) = self.kind(instruction.ty) {
              called.push(function);
            }
          }
          Op::Foreign(call) if !call.is_parallel => {
            let (name, symbol) = (clip(&call.library, 60), clip(&call.symbol, 60));
            let wanted = if call.is_async { "parallel async fn" } else { "parallel fn" };
            let message = format!(
              "'{symbol}' of '{name}' belongs to the main thread. If its library can work in several, write \
               '{wanted}'"
            );
            return Ok(Some((instruction.span, message)));
          }
          Op::ReadLine => {
            return Ok(Some((instruction.span, "Only the main thread can read 'stdin'".to_owned())));
          }
          op => {
            if let Some(variable) = op.variable()
              && let Some(message) = self.global_problem(variable)?
            {
              return Ok(Some((instruction.span, message)));
            }
          }
        }
        regions.extend(instruction.op.regions());
      }
    }
    Ok(None)
  }

  /// The other threads have a copy of the global variables that never change.
  fn global_problem(&mut self, variable: u32) -> Result<Option<String>> {
    let found = self.variables.get(variable as usize).ok_or_else(|| internal("unknown variable"))?;
    if found.global.is_none() {
      return Ok(None);
    }
    let (ty, constant, file) = (found.ty, found.constant, found.declared.file);
    let name = clip(&found.name, 60).to_string();
    if !constant {
      return Ok(Some(format!("'{name}' is a global 'let', which belongs to the main thread")));
    }
    // Of the objects of `std`, only `random` can change.
    if is_library(self.tree, file) {
      let message = "'random' belongs to the main thread. Write 'let random = Random.new();' here";
      return Ok((&*name == "random").then(|| message.to_owned()));
    }
    Ok(self.changeable(ty, &mut Vec::new()).map(|found| {
      let text = self.type_text(found);
      format!("'{name}' is global and '{}' can change, so it belongs to the main thread", clip(&text, 60))
    }))
  }
}
