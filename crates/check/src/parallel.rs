//! Parallel functions: the task that waits for the other thread, the body that
//! runs there, and what can cross between both.

use std::collections::HashSet;

use peak_bytecode::program::{FAILURE_TAG, SUCCESS_TAG, Type, types};
use peak_ir::{FunctionId, Instruction, Op, VariantCase};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Expr, ExprKind, Text};

use crate::base::{error, internal};
use crate::functions::bodies::PARAMETER_REASON;
use crate::functions::lookup::Method;
use crate::state::{Build, Checker, Kind, Node, Requirement};
use crate::types::TASK_ERROR;
use crate::variables::hidden;
use crate::warnings::is_library;

impl<'t> Checker<'t> {
  /// The function with the written body. It takes the place of the other one,
  /// whose code only waits for it.
  pub(crate) fn parallel_body(&mut self, outside: FunctionId, node: Node<'t>) -> Result<FunctionId> {
    let source = self.function(outside);
    let result = self.body_result(source);
    let mut body = source.clone();
    body.result = result;
    body.is_async = false;
    body.build = Build::Body;
    body.contract = None;
    body.defaults = Vec::new();
    let parameters = source.parameters.clone();
    let change = self.task_error_change(outside, node)?;
    self.check_crossing(node, &parameters, result)?;
    let id = self.next_function();
    self.functions.push(body);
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

  /// The types of a generic function are known in each version of it.
  fn check_crossing(&mut self, node: Node<'t>, parameters: &[Type], result: Type) -> Result<()> {
    let first = usize::from(node.parameters.first().is_some_and(|parameter| parameter.ty.is_none()));
    for (index, &ty) in parameters.iter().enumerate() {
      let parameter = node.parameters.get(index);
      let span = match parameter.and_then(|parameter| parameter.ty.as_ref()) {
        Some(written) if index >= first => written.name.span,
        _ => node.name.span,
      };
      self.require_crossing(ty, span)?;
    }
    let written = node.result.as_ref().map_or(node.name.span, |written| written.name.span);
    self.require_crossing(result, written)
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
    if self.is_named(ty) && !self.closes_anywhere(ty) {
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

  /// The parameter of a parallel function that an expression such as
  /// `list[0].name` starts with. What it has is a copy.
  fn copied_parameter(&self, expr: &Expr) -> Option<Text> {
    if self.active().is_none_or(|function| function.build != Build::Body) {
      return None;
    }
    let mut expr = expr;
    let name = loop {
      match &expr.kind {
        ExprKind::Member { left, .. } | ExprKind::Index { left, .. } | ExprKind::Unwrap { left, .. } => {
          expr = left;
        }
        ExprKind::Name { name, .. } => break name,
        _ => return None,
      }
    };
    let local = self.locals.iter().rfind(|local| local.name == name.text)?;
    (local.fixed == Some(PARAMETER_REASON)).then(|| name.text.clone())
  }

  /// Something changes what the expression gives.
  pub(crate) fn reject_copy(&self, target: &Expr, span: Span) -> Result<()> {
    match self.copied_parameter(target) {
      Some(name) => Err(Self::copy_error(&name, span)),
      None => Ok(()),
    }
  }

  /// As `reject_copy`, if the method changes its receiver.
  pub(crate) fn reject_copy_call(&mut self, target: &Expr, function: FunctionId, span: Span) {
    if let Some(name) = self.copied_parameter(target) {
      self.defer(Requirement::Copy(function), span, name);
    }
  }

  pub(crate) fn copy_error(name: &str, span: Span) -> Box<peak_source::Diagnostic> {
    let name = clip(name, 60);
    let message = format!(
      "'{name}' is a copy in a parallel function, so nobody outside sees this change. To change the copy, \
       write 'let own = {name};' first"
    );
    error(span, "C347", message)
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
