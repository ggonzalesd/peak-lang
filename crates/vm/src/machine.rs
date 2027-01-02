//! The state of a running program and the loop over its instructions.

use std::collections::VecDeque;
use std::sync::atomic::Ordering;

use peak_bytecode::program::TestEvent;

use crate::exec::foreign::Working;
use crate::exec::tasks::{Clock, Tasks};
use crate::heap::Heap;
use crate::io::Io;
use crate::op::{Code, Op};
use crate::parallel::launch::{Attention, Link};
use crate::parallel::share::Claim;
use crate::value::{Kind, Value};
use crate::{MAX_TRACE, TestOutcome, Trace};

/// Regions that can be active at once, with the bodies of calls.
pub(crate) const MAX_REGIONS: u32 = 10000;
const MESSAGE_LIMIT: usize = 4096;

/// Why the program stops.
pub(crate) enum Cause {
  /// A runtime error, which assert.stops can catch.
  Message(Vec<u8>),
  Assert {
    message: Vec<u8>,
    detail: Vec<u8>,
  },
  /// Something that verified code cannot do.
  Internal(&'static str),
  End,
  /// A parallel task has to look at its messages.
  Attention,
  /// A parallel task waits, and its thread can run another one.
  Idle,
  /// Nobody waits for a parallel task.
  Killed,
}

pub(crate) struct Failure(pub Box<Cause>);

pub(crate) type Run<T = ()> = Result<T, Failure>;

#[cold]
pub(crate) fn fail(message: &str) -> Failure {
  Failure(Box::new(Cause::Message(message.into())))
}

#[cold]
pub(crate) fn internal(what: &'static str) -> Failure {
  Failure(Box::new(Cause::Internal(what)))
}

#[cold]
pub(crate) fn out_of_memory() -> Failure {
  fail("Out of memory")
}

fn unheard(message: &[u8]) -> Vec<u8> {
  let error = message.strip_prefix(b"Expected Ok but found ").unwrap_or(message);
  [b"Nobody awaited a task that failed: ", error].concat()
}

/// What a call restores when it returns.
#[derive(Clone, Copy, Default)]
pub(crate) struct Frame {
  pub return_pc: u32,
  /// Its first variable slot.
  pub base: usize,
  /// Depth of the operand stack without its arguments.
  pub stack: usize,
  /// Regions that are active in its body.
  pub region: u32,
  pub loops: u32,
  pub handlers: u32,
  pub fields: u32,
}

pub(crate) struct Loop {
  /// Depth of the operand stack in its body.
  pub stack: usize,
  pub fields: usize,
  pub handlers: usize,
  pub walk: Walk,
}

pub(crate) enum Walk {
  Forever,
  /// The bias flips the top bit, which orders u64 values like signed ones.
  Range {
    index: i64,
    last: i64,
    bias: i64,
    running: bool,
  },
  List {
    object: u32,
    index: usize,
    length: usize,
  },
  Text {
    object: u32,
    position: usize,
  },
}

/// A block that changes what happens to errors or to the output.
pub(crate) enum Handler {
  Expect(Expect),
  /// Where the captured text of assert.prints starts.
  Capture(usize),
}

/// The state at the start of assert.stops or assert.fails.
#[derive(Clone, Copy)]
pub(crate) struct Expect {
  /// Index of its instruction.
  pub at: usize,
  pub end: usize,
  /// It expects an error value instead of a stop.
  pub error: bool,
  pub frames: usize,
  pub loops: usize,
  pub stack: usize,
  pub slots: usize,
  pub fields: usize,
  pub output: usize,
  /// What the machine has of shared cells.
  pub held: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum State {
  #[default]
  Running,
  /// It is at an `.await`, even if it already can go on.
  Waiting,
  /// It has to leave at its next `.await`.
  Leaving,
  /// It left its `.await`, and waits for the tasks that only it had.
  Parting,
  /// It closes what it has. Nobody can cancel it again.
  Closing,
  /// It left, and its number is free when its turn comes.
  Gone,
}

/// One thread of execution. Its program counter and stacks do not depend on
/// the Rust stack, so each async function has its own.
#[derive(Default)]
pub(crate) struct Task {
  pub pc: usize,
  /// The slot base and the region depth of the current call.
  pub base: usize,
  pub region: u32,
  pub stack: Vec<Value>,
  /// Variables of all active calls.
  pub slots: Vec<Value>,
  /// The first one is the main code.
  pub frames: Vec<Frame>,
  pub loops: Vec<Loop>,
  pub handlers: Vec<Handler>,
  /// Fields of the records that do not live in the heap.
  pub fields: Vec<Value>,
  /// Its object in the heap. The main code has none.
  pub promise: Option<u32>,
  /// The function that shows its error, plus one.
  pub unheard: u32,
  /// The tasks that only its next `.await` has.
  pub owned: Vec<u32>,
  /// What it waits for, if it is another task.
  pub awaiting: Option<u32>,
  pub state: State,
  /// A cancellation waits for the end of this `.await`.
  pub held: bool,
  /// Only a generator has it.
  pub generator: Option<Box<Generator>>,
  /// It has something to close if it leaves this `.await`, which gives an
  /// Option.
  pub open: bool,
  /// It waits for a parallel task.
  pub launched: bool,
  /// What it asked of a shared cell.
  pub claim: Option<Box<Claim>>,
  /// The call of C that works for it in another thread.
  pub foreign: Option<Box<Working>>,
  /// What it awaits has come, and its turn has not.
  pub arrived: bool,
  /// What it has open in a `using` or in a loop over a generator.
  pub guards: u32,
}

/// What a task that gives several values has of its own. One that waits for
/// someone to ask has `SUSPENDED` in `awaiting`, and `open` after its start.
#[derive(Default)]
pub(crate) struct Generator {
  /// Its values come from tasks, so it can use `.await`.
  pub waits: bool,
  /// The promises of the next values that someone asked for.
  pub asked: VecDeque<u32>,
  /// The promise of its last value.
  pub output: Option<u32>,
}

/// No promise has this number.
pub(crate) const SUSPENDED: u32 = u32::MAX;

pub(crate) struct Machine<'a> {
  pub code: &'a Code,
  pub heap: Heap<'a>,
  pub globals: Vec<Value>,
  /// The one that runs.
  pub task: Task,
  pub tasks: Tasks,
  /// Text printed inside assert.prints, which can be nested.
  pub output: Vec<u8>,
  pub captures: usize,
  pub io: Box<dyn Io + 'a>,
  pub attention: Attention<'a>,
  pub link: Option<Box<Link<'a>>>,
  /// The runtime counts it among the ones that wait for the host.
  pub hosted: bool,
  pub test: u32,
  pub case: u32,
  pub event: TestEvent,
  pub title: Vec<u8>,
}

impl<'a> Machine<'a> {
  pub fn new(
    code: &'a Code,
    globals: usize,
    io: Box<dyn Io + 'a>,
    attention: Attention<'a>,
    (test, case): (u32, u32),
    clock: Clock,
  ) -> Self {
    let mut task = Task { pc: code.main.entry as usize, ..Task::default() };
    task.slots.resize(code.main.slots as usize, Value::default());
    task.stack.reserve(code.main.operands);
    task.frames.push(Frame::default());
    Self {
      code,
      heap: Heap::new(&code.constants),
      globals: vec![Value::kind_only(Kind::Uninitialized); globals],
      task,
      tasks: Tasks::new(clock),
      output: Vec::new(),
      captures: 0,
      io,
      attention,
      link: None,
      hosted: false,
      test,
      case,
      event: TestEvent::Waiting,
      title: Vec::new(),
    }
  }

  pub fn run(mut self) -> TestOutcome {
    let failure = loop {
      let Err(failure) = self.steps() else { continue };
      if let Err(failure) = self.recover(failure) {
        break failure;
      }
    };
    self.outcome(failure)
  }

  /// Runs until the program ends or stops. The counter lives in a local, which
  /// the compiler keeps in a register, so the task has it only for the
  /// instructions that move it and after an error.
  #[inline(never)]
  pub(crate) fn steps(&mut self) -> Run {
    let code = self.code;
    let mut pc = self.task.pc;
    loop {
      let Some(&op) = code.ops.get(pc) else { return Err(internal("jump outside the code")) };
      pc += 1;
      if let Err(failure) = self.step(op, &mut pc) {
        self.task.pc = pc;
        return Err(failure);
      }
    }
  }

  #[inline(always)]
  fn step(&mut self, op: Op, pc: &mut usize) -> Run {
    match op {
      Op::Int(bits) => self.push(Value::number(bits)),
      Op::Bool(truth) => self.push(Value::boolean(truth)),
      Op::Load(slot) => self.load(slot)?,
      Op::Store(slot) => {
        let value = self.pop()?;
        self.store(slot, value)?;
      }
      Op::Add => self.integers(i64::checked_add)?,
      Op::Subtract => self.integers(i64::checked_sub)?,
      Op::Multiply => self.integers(i64::checked_mul)?,
      Op::Operate { kind, operator } => self.operate(kind.into(), operator)?,
      Op::AddInt(right) => self.with_integer(i64::checked_add, right)?,
      Op::SubtractInt(right) => self.with_integer(i64::checked_sub, right)?,
      Op::CompareJump { mask, target, level } => {
        let holds = self.comparison(mask)?;
        self.enter(level)?;
        if !holds {
          *pc = target as usize;
        }
      }
      Op::Compare(mask) => self.compare(mask)?,
      Op::Jump(target) => *pc = target as usize,
      Op::JumpIfNot { target, level } => {
        let condition = self.pop()?;
        self.enter(level)?;
        if condition.bits == 0 {
          *pc = target as usize;
        }
      }
      Op::Call { function, level } => {
        self.task.pc = *pc;
        let done = self.call(function as usize, level, None, false);
        *pc = self.task.pc;
        done?;
      }
      Op::Return => {
        let result = self.pop()?;
        self.leave_call(result)?;
        *pc = self.task.pc;
      }
      Op::RangeNext { slot, body, level } => self.range_next(pc, slot, body, level)?,
      Op::ListNext { slot, body, level } => self.list_next(pc, slot, body, level)?,
      // The rest reads and writes the counter of the task.
      _ => {
        self.task.pc = *pc;
        let done = self.control(op);
        *pc = self.task.pc;
        done?;
      }
    }
    Ok(())
  }

  #[inline(never)]
  fn control(&mut self, op: Op) -> Run {
    match op {
      Op::Text(object) => self.push(Value::text(object)),
      Op::Nil => self.push(Value::default()),
      Op::CallValue { count, level } => self.call_value(count as usize, level)?,
      Op::Try => self.try_value()?,
      Op::IfVariant { tag, binding, target, level } => self.if_variant(tag, binding, target, level)?,
      Op::Match { table, level } => self.match_variant(table as usize, level)?,
      Op::Check { level } => self.enter(level)?,
      Op::Bind(slot) => {
        let value = self.top()?;
        self.store(slot, value)?;
      }
      Op::Test(next) => {
        if self.pop()?.bits == 0 {
          self.task.pc = next as usize;
        }
      }
      Op::Unbind(slot) => {
        let value = self.pop()?;
        self.store(slot, value)?;
      }
      Op::And { end, level } => self.short_circuit(false, end, level)?,
      Op::Or { end, level } => self.short_circuit(true, end, level)?,
      Op::Catch { binding, end, level } => self.catch(binding, end, level)?,
      Op::Unwrap { option } => self.unwrap_value(option)?,
      Op::Forever { level } => self.forever(level)?,
      Op::Repeat { body, level } => self.repeat(body, level)?,
      Op::Range { inclusive, unsigned } => self.range(inclusive, unsigned)?,
      Op::ListLoop => self.list_loop()?,
      Op::TextLoop => self.text_loop()?,
      Op::TextNext { slot, body, level, bytes } => self.text_next(slot, body, level, bytes)?,
      Op::Break { distance, target } => self.leave_loop(distance, target, true)?,
      Op::Continue { distance, target } => self.leave_loop(distance, target, false)?,
      Op::BreakIfNot(target) => {
        if self.pop()?.bits == 0 {
          self.leave_loop(0, target, true)?;
        }
      }
      Op::Expect { error, level, end } => self.expect(error, level, end as usize)?,
      Op::EndExpect => self.end_expect()?,
      Op::Capture { level } => self.capture(level)?,
      Op::EndCapture => self.end_capture()?,
      Op::Begin { unheard } => self.begin_task(unheard)?,
      Op::Await => self.await_task()?,
      Op::Own => self.own_task()?,
      Op::Hold => self.task.held = true,
      Op::AwaitOpen => {
        self.task.open = true;
        self.await_task()?;
      }
      Op::Leave => self.leave_closed()?,
      Op::Pending => self.pending_task()?,
      Op::Settle { unheard } => self.settle_task(unheard)?,
      Op::Cancel => self.cancel_task()?,
      Op::Pause => self.pause()?,
      Op::Now => self.push(Value::number(i64::try_from(self.tasks.clock.now()).unwrap_or(i64::MAX))),
      Op::Host { waits } => self.ask_host(waits)?,
      Op::Finish => self.finish_main()?,
      Op::Launch(function) => self.launch(function)?,
      Op::Guard(opens) => self.guard(opens),
      Op::Cell(step) => self.cell_step(step)?,
      Op::Generate { waits, output } => self.begin_generator(waits, output)?,
      Op::Output => self.keep_output()?,
      Op::Outcome => self.read_output()?,
      Op::Yield => self.yield_value()?,
      Op::Resume => self.resume_generator()?,
      Op::Retire => self.retire_generator()?,
      Op::Advance { closes } => self.advance_generator(closes)?,
      Op::Halt => self.end_main(TestEvent::Waiting)?,
      Op::Missing => return Err(internal("a function without return")),
      _ => self.data(op)?,
    }
    Ok(())
  }

  fn data(&mut self, op: Op) -> Run {
    match op {
      Op::Record { start, count, local, frozen } => {
        self.record(start as usize, count.into(), local)?;
        if frozen {
          self.freeze()?;
        }
      }
      Op::Freeze => self.freeze()?,
      Op::Copy { thaws } => self.copy(thaws)?,
      Op::SetField(index) => self.set_field(index as usize)?,
      Op::GetField(index) => self.get_field(index as usize)?,
      Op::Payload(tag) => self.payload(tag)?,
      Op::Variant { tag, payload } => self.variant(tag, payload)?,
      Op::Method { function, bound } => self.function_value(function, bound)?,
      Op::Closure { function, captured } => self.function_value(function, captured)?,
      Op::Take(slot) => self.take(slot)?,
      Op::Global(index) => self.global(index as usize)?,
      Op::SetGlobal(index) => self.set_global(index as usize)?,
      Op::Dup => {
        let value = self.top()?;
        self.push(value);
      }
      Op::Drop => {
        self.pop()?;
      }
      Op::Arrange { start, count } => self.arrange(start as usize, count.into())?,
      Op::Hash(kind) => self.hash(kind.into())?,
      Op::Not => {
        let value = self.pop()?;
        self.push(Value::boolean(value.bits == 0));
      }
      Op::Convert { from, to } => self.convert(from.into(), to.into())?,
      Op::Wrap(to) => self.wrap(to.into())?,
      Op::Parse(kind) => self.parse(kind.into())?,
      Op::Format(kind) => self.format(kind.into())?,
      _ => self.library(op)?,
    }
    Ok(())
  }

  fn library(&mut self, op: Op) -> Run {
    match op {
      Op::Foreign(index) => self.call_foreign(index)?,
      Op::Native(index) => self.native(index as usize)?,
      Op::NewList(count) => self.make_list(count as usize)?,
      Op::FillList { length } => self.fill_list(length)?,
      Op::ListMethod { method, element } => self.list_method(method, element)?,
      Op::ListGet => self.list_get()?,
      Op::ListTake => self.list_take()?,
      Op::ListPeek => self.list_peek()?,
      Op::ListSet => self.list_set()?,
      Op::TextMethod(method) => self.text_method(method)?,
      Op::Concat(count) => self.concatenate(count as usize)?,
      Op::ReadLine => self.read_line()?,
      Op::Write { error } => self.write(error)?,
      Op::InTest { first, last } => {
        self.push(Value::boolean(self.test >= first && self.test < last));
      }
      Op::Event(event) => self.test_event(event)?,
      Op::AssertFail => self.assert_fail()?,
      Op::NextCase => {
        self.push(Value::boolean(self.case == 0));
        self.case = self.case.wrapping_sub(1);
      }
      Op::Title => self.set_title()?,
      _ => return Err(internal("instruction without a handler")),
    }
    Ok(())
  }

  #[inline]
  pub fn push(&mut self, value: Value) {
    self.task.stack.push(value);
  }

  #[inline]
  pub fn pop(&mut self) -> Run<Value> {
    self.task.stack.pop().ok_or_else(|| internal("empty stack"))
  }

  #[inline]
  pub fn top(&self) -> Run<Value> {
    self.task.stack.last().copied().ok_or_else(|| internal("empty stack"))
  }

  #[inline]
  pub fn top_start(&self, count: usize) -> Run<usize> {
    self.task.stack.len().checked_sub(count).ok_or_else(|| internal("missing operands"))
  }

  /// An operand below the top, which is at depth zero.
  pub fn operand(&self, depth: usize) -> Run<Value> {
    let index = self.top_start(depth + 1)?;
    self.task.stack.get(index).copied().ok_or_else(|| internal("missing operands"))
  }

  pub fn slot(&mut self, slot: u32) -> Run<&mut Value> {
    let index = self.task.base + slot as usize;
    self.task.slots.get_mut(index).ok_or_else(|| internal("unknown variable"))
  }

  #[inline]
  pub fn store(&mut self, slot: u32, value: Value) -> Run {
    *self.slot(slot)? = value;
    Ok(())
  }

  /// Checks a region `level` deep in the current call, which every loop and
  /// branch starts.
  #[inline]
  pub fn enter(&self, level: u16) -> Run {
    self.check_region(self.task.region + u32::from(level))
  }

  #[inline]
  pub fn check_region(&self, depth: u32) -> Run {
    if depth > MAX_REGIONS {
      return Err(fail("Call depth exceeded"));
    }
    Ok(())
  }

  /// Every loop and call goes through here, so a program can always stop.
  #[inline]
  pub fn turn(&self) -> Run {
    let flag = match &self.attention {
      Attention::Main(flag) => flag,
      Attention::Mail(mail) => &mail.attention,
    };
    if flag.load(Ordering::Relaxed) { Err(self.called()) } else { Ok(()) }
  }

  #[cold]
  fn called(&self) -> Failure {
    match self.attention {
      Attention::Main(_) => fail("Interrupted"),
      Attention::Mail(_) => Failure(Box::new(Cause::Attention)),
    }
  }

  pub fn is_interrupted(&self) -> bool {
    matches!(self.attention, Attention::Main(flag) if flag.load(Ordering::Relaxed))
  }

  fn guard(&mut self, opens: bool) {
    if opens {
      self.task.guards += 1;
    } else {
      self.task.guards = self.task.guards.saturating_sub(1);
      self.remind();
    }
  }

  /// The message of what stopped a parallel task.
  pub(crate) fn message_of(&self, failure: Failure) -> Vec<u8> {
    match *failure.0 {
      Cause::Message(message) if self.tasks.is_unheard => unheard(&message),
      Cause::Message(message) | Cause::Assert { message, .. } => message,
      Cause::Internal(what) => std::format!("Internal error: {what}").into_bytes(),
      _ => Vec::new(),
    }
  }

  /// Where the current code was called, and where the tasks that wait for it
  /// are, from the last one.
  pub(crate) fn calls(&self) -> Vec<usize> {
    fn returns(task: &Task) -> impl Iterator<Item = usize> {
      task.frames.iter().skip(1).rev().map(|frame| frame.return_pc as usize)
    }
    // Who asked a generator for a value waits for the one of that value.
    fn given(task: &Task) -> Option<u32> {
      let asked = task.generator.as_ref().and_then(|generator| generator.asked.front().copied());
      asked.or(task.promise)
    }
    let tasks = &self.tasks;
    let mut last = &self.task;
    let mut calls: Vec<usize> = returns(last).collect();
    // The ones that started it without waiting yet.
    for task in tasks.callers.iter().rev().filter_map(|&id| tasks.parked.get(id as usize)?.as_ref()) {
      calls.push(task.pc);
      calls.extend(returns(task));
      last = task;
    }
    // A task cannot be twice in the way.
    for _ in 0..tasks.parked.len() {
      let Some(promise) = given(last) else { break };
      let waits = |task: &&Task| task.awaiting == Some(promise);
      let Some(task) = tasks.parked.iter().flatten().find(waits) else { break };
      calls.push(task.pc);
      calls.extend(returns(task));
      last = task;
    }
    calls
  }

  fn outcome(mut self, failure: Failure) -> TestOutcome {
    // The error comes from where the task failed, not from the function that
    // shows it.
    if self.tasks.is_unheard
      && let Some(frame) = self.task.frames.get(1)
    {
      self.task.pc = frame.return_pc as usize;
      self.task.frames.truncate(1);
    }
    let offset = |pc: usize| {
      let offset = pc.checked_sub(1).and_then(|at| self.code.offsets.get(at));
      offset.map_or(0, |&offset| offset as usize)
    };
    let calls = self.calls();
    let mut trace = Trace {
      offset: offset(self.task.pc),
      call_count: calls.len(),
      calls: calls.into_iter().take(MAX_TRACE).map(offset).collect(),
      detail: None,
      event: self.event,
      title: self.title,
    };
    let limited = |mut text: Vec<u8>| {
      text.truncate(MESSAGE_LIMIT - 1);
      text
    };
    let failure = match *failure.0 {
      Cause::Message(message) if self.tasks.is_unheard => Some(limited(unheard(&message))),
      Cause::Message(message) => Some(limited(message)),
      Cause::Assert { message, detail } => {
        trace.detail = Some(limited(detail));
        Some(limited(message))
      }
      Cause::Internal(what) => Some(std::format!("Internal error: {what}").into_bytes()),
      Cause::End | Cause::Attention | Cause::Idle | Cause::Killed => None,
    };
    TestOutcome { failure, trace, left: self.tasks.leaving, status: self.tasks.status }
  }
}
