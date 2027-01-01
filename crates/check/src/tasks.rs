//! Tasks: the calls of async functions and what waits for them.

use crate::base::error;
use crate::calls::arguments::{call_arguments, unexpected_argument};
use crate::expressions::expression::{ChainKind, require};
use crate::notes::Meaning;
use crate::offers::shown;
use crate::state::{Build, Chain, Checker, Function, Kind};
use crate::types::{TASK_CANCELLED, TASK_ERROR, plain_definition, unnamed};
use crate::variables::hidden;
use peak_bytecode::program::{FAILURE_TAG, SUCCESS_TAG, Type, types};
use peak_ir::{FunctionId, Op, Slot, VariantCase};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Expr, ExprKind, Name};

/// The native function that waits for a time. It has no code in Rust: it is an
/// instruction of the machine.
const SLEEP: &str = "std/time.sleep";
/// The time of the machine, which in a test is not the real one.
const NOW: &str = "std/time.now";
const PRELUDE_NOW: &str = "std/prelude.now";
/// The ones of a task without code.
const PENDING: &str = "std/task.pending";
const SETTLE: &str = "std/task.settle";
/// The ones of the prelude for generators.
const GENERATE_NEXT: &str = "std/prelude.resume";
const GENERATE_CLOSE: &str = "std/prelude.retire";
const GENERATE_ADVANCE: &str = "std/prelude.advance";
const GENERATE_FINISH: &str = "std/prelude.finish";
const GENERATE_OUTPUT: &str = "std/prelude.outcome";
/// The ones of files, connections and processes: whether they wait.
const HOST: [(&str, bool); 9] = [
  ("std/fs.request", true),
  ("std/fs.call", false),
  ("std/http.request", true),
  ("std/http.call", false),
  ("std/net.request", true),
  ("std/net.call", false),
  ("std/tls.call", false),
  ("std/process.request", true),
  ("std/process.call", false),
];

impl<'t> Checker<'t> {
  pub(crate) fn task_type(&mut self, result: Type) -> Type {
    let found = self
      .types
      .iter()
      .position(|definition| definition.kind == Kind::Task && definition.members[0].payload == result);
    match found {
      Some(index) => types::FIRST_ENUM + index as Type,
      None => self.register_type(plain_definition(None, Kind::Task, vec![unnamed(result)])),
    }
  }

  /// What the body of a function returns, which for an async one is not what
  /// its call gives. The task of an anonymous one is made after its body.
  pub(crate) fn body_result(&self, function: &Function) -> Type {
    if function.generator.is_some() {
      return self.payload_type(self.generated(function.result), 0);
    }
    match function.is_async && function.build != Build::Lambda {
      true => self.payload_type(function.result, 0),
      false => function.result,
    }
  }

  pub(crate) fn is_sleep(&self, function: &Function<'t>) -> Result<bool> {
    let valid = function.is_async && self.payload_type(function.result, 0) == types::VOID;
    Ok(valid && function.parameters == [types::INTEGER] && self.native_name(function)? == SLEEP)
  }

  /// `pending` and `settle`, which are also instructions.
  pub(crate) fn promise_native(&mut self, id: FunctionId, span: Span) -> Result<bool> {
    let function = self.function(id);
    let (name, result) = (self.native_name(function)?, function.result);
    if let Some(op) = Self::sync_native(&name) {
      self.sync_body(id, op, span);
      return Ok(true);
    }
    if self.type_map_native(id, &name, span) {
      return Ok(true);
    }
    let function = self.function(id);
    let value = function.parameters.get(1).copied().unwrap_or(types::EMPTY);
    match &*name {
      NOW | PRELUDE_NOW => self.emit(Op::Now, types::INTEGER, span),
      PENDING => self.emit(Op::Pending, result, span),
      SETTLE => {
        let unheard = self.unheard(value, span);
        self.emit(Op::Settle { unheard }, types::BOOLEAN, span)
      }
      GENERATE_NEXT => self.emit(Op::Resume, result, span),
      GENERATE_CLOSE => self.emit(Op::Retire, types::VOID, span),
      GENERATE_ADVANCE => self.emit(Op::Advance { closes: false }, result, span),
      GENERATE_FINISH => self.emit(Op::Advance { closes: true }, result, span),
      GENERATE_OUTPUT => self.emit(Op::Outcome, result, span),
      _ => match Self::host_native(&name) {
        Some(waits) => self.emit(Op::Host { waits }, types::VOID, span),
        None => return Ok(false),
      },
    };
    Ok(true)
  }

  pub(crate) fn is_promise_native(name: &str) -> bool {
    matches!(
      name,
      NOW
        | PRELUDE_NOW
        | PENDING
        | SETTLE
        | GENERATE_NEXT
        | GENERATE_CLOSE
        | GENERATE_ADVANCE
        | GENERATE_FINISH
        | GENERATE_OUTPUT
    ) || Self::host_native(name).is_some()
      || Self::sync_native(name).is_some()
      || Self::is_type_map_native(name)
  }

  /// Whether a native function of the host waits, if it is one.
  fn host_native(name: &str) -> Option<bool> {
    HOST.iter().find(|(native, _)| *native == name).map(|&(_, waits)| waits)
  }

  /// The function that shows the error of a result, if it can have one.
  fn unheard(&mut self, result: Type, span: Span) -> Option<FunctionId> {
    let fallible = self.kind(result) == Some(Kind::Result) && !self.is_abstract(result);
    let unheard = fallible.then(|| self.built_function(Build::Unheard, result, span));
    if let Some(function) = unheard {
      self.use_function(function, span);
    }
    unheard
  }

  /// The first instruction of an async function: the rest of it is a task.
  /// `result` is what the task gives. The other function stops the program
  /// with the error of the task, if nobody awaits it.
  pub(crate) fn begin_task(&mut self, result: Type, span: Span) {
    let unheard = self.unheard(result, span);
    self.emit(Op::Begin { unheard }, types::EMPTY, span);
  }

  /// The body of the function that `begin_task` names.
  pub(crate) fn build_unheard(&mut self, result: Type, span: Span) -> Result<()> {
    self.read_slot(result, 0, span);
    self.add_local(hidden(result));
    self.unwrap_result(result, false, span)?;
    self.emit(Op::Return, types::EMPTY, span);
    Ok(())
  }

  /// Main code can wait, and so can an async function.
  pub(crate) fn require_async(&self, mark: Span) -> Result<()> {
    if self.active().is_some_and(|function| {
      !function.is_async && function.build != Build::Body && function.generator != Some(true)
    }) {
      let message = "Only an async function can use '.await'. Write 'async' before it";
      return Err(error(mark, "C337", message));
    }
    Ok(())
  }

  /// Remembers a variable whose task has an error, for the warning if nobody
  /// uses it. The name `_` ignores it on purpose.
  pub(crate) fn note_task(&mut self, name: &Name, ty: Type) {
    let fallible =
      self.kind(ty) == Some(Kind::Task) && self.kind(self.payload_type(ty, 0)) == Some(Kind::Result);
    if self.notes.is_some() && fallible && &*name.text != "_" {
      self.fallible_tasks.push(name.clone());
    }
  }

  /// `task.await`, or the same for each task of a tuple.
  pub(crate) fn await_value(&mut self, ty: Type, node: &Expr) -> Result<Type> {
    self.require_async(node.mark)?;
    self.origin = 0;
    if self.kind(ty) == Some(Kind::Task) {
      let result = self.payload_type(ty, 0);
      if self.gave_new_task() {
        self.emit(Op::Own, types::EMPTY, node.mark);
      }
      self.require_using(result, node.mark)?;
      self.wait_open(result, node.mark)?;
      return Ok(result);
    }
    let tasks: Vec<Type> = match self.is_tuple(ty) {
      true => self.members(ty).iter().map(|member| member.payload).collect(),
      false => Vec::new(),
    };
    if tasks.is_empty() || tasks.iter().any(|&task| self.kind(task) != Some(Kind::Task)) {
      let text = self.type_text(ty);
      let message = format!("'.await' needs a task or a tuple of tasks, but this is '{text}'");
      return Err(error(node.mark, "C337", message));
    }
    let literal = matches!(&node.kind, ExprKind::Await { left } if matches!(left.kind, ExprKind::Tuple(_)));
    let owned = if literal { std::mem::take(&mut self.owned_parts) } else { Vec::new() };
    self.await_tuple(ty, &tasks, &owned, node.mark)
  }

  /// Whether the last instruction called an async function. Only what comes
  /// next has its task, so a cancellation takes both.
  pub(crate) fn gave_new_task(&self) -> bool {
    match self.region.last().map(|last| &last.op) {
      Some(Op::Call(function)) => self.function(*function).is_async || self.hands_task(*function),
      _ => false,
    }
  }

  /// Waits for all of them, and then looks for the first error.
  fn await_tuple(&mut self, ty: Type, tasks: &[Type], owned: &[bool], span: Span) -> Result<Type> {
    let mut failure = types::EMPTY;
    let mut parts = Vec::with_capacity(tasks.len());
    for &task in tasks {
      let result = self.payload_type(task, 0);
      if self.kind(result) != Some(Kind::Result) {
        parts.push(result);
        continue;
      }
      parts.push(self.payload_type(result, SUCCESS_TAG as usize));
      let found = self.payload_type(result, FAILURE_TAG as usize);
      if failure != types::EMPTY && failure != found {
        return Err(error(span, "C337", "These tasks have different errors. Await them one by one"));
      }
      failure = found;
    }
    let empty = parts.iter().filter(|&&part| part == types::VOID).count();
    if empty != 0 && empty != parts.len() {
      let message = "Some of these tasks have no value, so they cannot be in the same tuple as the others";
      return Err(error(span, "C337", message));
    }
    let values = if empty == 0 { self.tuple_type(&parts) } else { types::VOID };
    self.require_using(values, span)?;
    // The verifier keeps these variables until the block ends.
    let source = self.store_hidden(ty, span);
    for (index, &task) in tasks.iter().enumerate() {
      if owned.get(index) == Some(&true) {
        self.read_slot(ty, source, span);
        self.emit(Op::Field(index as u32), task, span);
        self.emit(Op::Own, types::EMPTY, span);
        self.emit(Op::Drop, types::EMPTY, span);
      }
    }
    let mut results = Vec::with_capacity(tasks.len());
    for (index, &task) in tasks.iter().enumerate() {
      let result = self.payload_type(task, 0);
      self.read_slot(ty, source, span);
      self.emit(Op::Field(index as u32), task, span);
      self.wait_open(result, span)?;
      results.push((result, self.store_hidden(result, span)));
    }
    let mut whole = values;
    if failure != types::EMPTY {
      whole = self.standard_enum(Kind::Result, values, failure, span)?;
    }
    let saved = self.locals.len();
    self.gather(&results, values, whole, span)?;
    self.locals.truncate(saved);
    Ok(whole)
  }

  /// Nests one test for each result that can fail. The first error is the
  /// value, and the innermost body makes the tuple. Each result has its slot.
  fn gather(&mut self, results: &[(Type, Slot)], values: Type, whole: Type, span: Span) -> Result<()> {
    let next = results.iter().position(|&(result, _)| self.kind(result) == Some(Kind::Result));
    let found = next.filter(|_| whole != values).and_then(|index| results.get(index).copied());
    let (Some(index), Some((result, slot))) = (next, found) else {
      if values == types::VOID {
        self.emit(Op::Unit, values, span);
      } else {
        for &(result, slot) in results {
          self.read_slot(result, slot, span);
        }
        self.emit(Op::Struct { order: (0..results.len() as u32).collect() }, values, span);
      }
      if whole != values {
        self.construct(whole, SUCCESS_TAG, span);
      }
      return Ok(());
    };
    let value = self.payload_type(result, SUCCESS_TAG as usize);
    let failure = self.payload_type(result, FAILURE_TAG as usize);
    let good = self.add_local(hidden(value));
    let bad = self.add_local(hidden(failure));
    let (failed, ()) = self.nested(|checker| {
      checker.read_slot(failure, bad, span);
      checker.construct(whole, FAILURE_TAG, span);
      Ok(())
    })?;
    let mut rest = results.to_vec();
    if let Some(entry) = rest.get_mut(index) {
      *entry = (value, good);
    }
    let (body, ()) = self.nested(|checker| checker.gather(&rest, values, whole, span))?;
    let cases = vec![
      VariantCase { tag: SUCCESS_TAG, slot: Some(good), body },
      VariantCase { tag: FAILURE_TAG, slot: Some(bad), body: failed },
    ];
    self.read_slot(result, slot, span);
    self.emit(Op::Match(cases), whole, span);
    Ok(())
  }

  fn cancel_text(&self, result: Type) -> String {
    format!("() -> Task<Option<{}>>", self.type_text(result))
  }

  /// The methods that the language gives to a task.
  pub(crate) fn note_task_methods(&self, ty: Type) {
    let result = self.payload_type(ty, 0);
    self.note_given(&shown("cancel"), "Task", Meaning::Method, || self.cancel_text(result));
    self.note_given(&shown("detach"), "Task", Meaning::Method, || "() -> void".to_owned());
  }

  /// `cancel` and `detach`.
  pub(crate) fn task_member(&mut self, ty: Type, name: &'t Name, chain: &mut Chain<'t>) -> Result<Type> {
    let result = self.payload_type(ty, 0);
    let cancels = match &*name.text {
      "cancel" => true,
      "detach" => false,
      _ => {
        if matches!(&*name.text, "map_ok" | "map_err" | "and_then") {
          let message = format!("This task cannot fail, so it has no '{}'. Use 'map'", name.text);
          return Err(error(name.span, "C256", message));
        }
        let hint = "Use '.await' to get its value";
        return Err(error(name.span, "C256", format!("A task has no '{}'. {hint}", name.text)));
      }
    };
    self.note_given(name, "Task", Meaning::Method, || {
      if cancels { self.cancel_text(result) } else { "() -> void".to_owned() }
    });
    let call = require(chain, ChainKind::Call, name.after, '(')?;
    if !call_arguments(call).is_empty() {
      return Err(error(unexpected_argument(call, 0), "C100", "Too many arguments"));
    }
    if cancels {
      return self.cancel_task(result, name.span);
    }
    if self.kind(result) == Some(Kind::Result) {
      let message = "This task can fail, so nobody would see its error. Await it, or handle the error \
        inside another task";
      return Err(error(name.span, "C338", message));
    }
    self.emit(Op::Drop, types::EMPTY, name.span);
    self.emit(Op::Unit, types::VOID, name.span);
    self.origin = 0;
    Ok(types::VOID)
  }
  /// Only if the error of the task can come from `TaskCancelled` or `TaskError`,
  /// which is what the ones that wait for it get.
  pub(crate) fn cancel_task(&mut self, result: Type, span: Span) -> Result<Type> {
    let fallible = self.kind(result) == Some(Kind::Result);
    let failure = if fallible { self.payload_type(result, FAILURE_TAG as usize) } else { types::EMPTY };
    let same = self.layout(failure) == TASK_CANCELLED;
    let mut reason = TASK_CANCELLED;
    let mut change = if fallible && !same { self.find_from(reason, failure)? } else { None };
    if fallible && !same && change.is_none() {
      // What a parallel function needs. It has `Cancelled` too.
      change = self.find_from(TASK_ERROR, failure)?;
      reason = TASK_ERROR;
    }
    if !same && change.is_none() {
      let message = if fallible {
        let name = self.type_text(failure);
        let name = clip(&name, 90);
        format!("This task cannot be cancelled. It needs 'impl From<TaskCancelled> for {name}'")
      } else {
        "This task cannot be cancelled, because its function has no '! TaskCancelled'".to_owned()
      };
      return Err(error(span, "C339", message));
    }
    if reason == TASK_ERROR {
      // `Cancelled` is its second variant.
      self.construct(TASK_ERROR, 1, span);
    } else {
      self.construct(TASK_CANCELLED, 0, span);
    }
    if let Some(method) = change {
      self.call_method(method, types::EMPTY, span)?;
    }
    self.construct(result, FAILURE_TAG, span);
    let found = self.standard_enum(Kind::Option, result, types::EMPTY, span)?;
    let task = self.task_type(found);
    self.emit(Op::Cancel, task, span);
    self.origin = 0;
    Ok(task)
  }
}
