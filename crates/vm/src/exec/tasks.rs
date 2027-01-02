//! The event loop. One task runs at a time.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use peak_bytecode::program::{FAILURE_TAG, MAX_CALLS, SUCCESS_TAG, TestEvent};

use peak_host::Host;

use crate::exec::foreign::Busy;
use crate::exec::streams::LINE_LIMIT;
use crate::heap::{Heap, Object, Promise};
use crate::machine::{
  Cause, Failure, Frame, Handler, Machine, Run, SUSPENDED, State, Task, fail, internal, out_of_memory,
};
use crate::parallel::clock::Time;
use crate::parallel::share::Claim;
use crate::value::Value;

/// Tasks that run before looking at the clock, so that they cannot stop the
/// ones that sleep.
const TURNS: u32 = 64;
/// The longest sleep without looking at `interrupted`.
pub(crate) const NAP: Duration = Duration::from_millis(50);

pub(crate) enum Clock {
  Real(Instant),
  /// The time of a test, which passes when nothing else can run.
  False(u64),
  /// The one of every thread of a program.
  Shared(Arc<Time>),
}

impl Clock {
  pub fn real() -> Self {
    Self::Real(Instant::now())
  }

  /// Microseconds since the start.
  pub(crate) fn now(&self) -> u64 {
    match self {
      Self::Real(start) => u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX),
      Self::False(now) => *now,
      Self::Shared(time) => time.now(),
    }
  }
}

/// A task that failed and that nobody has awaited yet.
pub(super) struct Unheard {
  pub promise: u32,
  /// The function that stops with its error, plus one.
  pub function: u32,
  pub pc: usize,
}

pub(crate) struct Tasks {
  /// The ones that do not run now, by number. The main code is the first one.
  pub(crate) parked: Vec<Option<Task>>,
  pub(super) free: Vec<u32>,
  pub(super) current: u32,
  /// They started the current one, which has not reached an `.await`.
  pub(crate) callers: Vec<u32>,
  pub(crate) ready: VecDeque<u32>,
  /// The time and the order in which each one arrived.
  sleeping: BinaryHeap<Reverse<(u64, u64, u32)>>,
  arrivals: u64,
  /// The ones that wait for a line of the input, in order.
  reading: VecDeque<u32>,
  turns: u32,
  pub(crate) clock: Clock,
  pub host: Box<Host>,
  /// The tasks that wait for the host, by the number of the operation.
  pub(crate) jobs: HashMap<i64, u32>,
  /// The pointers that functions of C use in other threads.
  pub(super) busy: Vec<Busy>,
  /// Some task left since the last look at `jobs`.
  pub(crate) any_left: bool,
  /// The exit status of the program.
  pub status: u8,
  pub(super) unheard: Vec<Unheard>,
  /// The main code ended, and this is what it tells the runner.
  ending: Option<TestEvent>,
  /// Someone can ask the program to leave.
  pub leave: Option<&'static AtomicBool>,
  /// It is leaving: only what closes runs.
  pub leaving: bool,
  /// The program is showing the error of an unheard task.
  pub is_unheard: bool,
  /// What the body of a parallel function returned.
  pub given: Option<Value>,
}

impl Tasks {
  pub fn new(clock: Clock) -> Self {
    Self {
      parked: vec![None],
      free: Vec::new(),
      current: 0,
      callers: Vec::new(),
      ready: VecDeque::new(),
      sleeping: BinaryHeap::new(),
      arrivals: 0,
      reading: VecDeque::new(),
      turns: 0,
      clock,
      host: Box::new(Host::new(Vec::new())),
      jobs: HashMap::new(),
      busy: Vec::new(),
      any_left: false,
      status: 0,
      unheard: Vec::new(),
      ending: None,
      leave: None,
      leaving: false,
      is_unheard: false,
      given: None,
    }
  }

  pub(crate) fn slot(&mut self, id: u32) -> Run<&mut Option<Task>> {
    self.parked.get_mut(id as usize).ok_or_else(|| internal("unknown task"))
  }

  /// One that is at an `.await`. A generator can wait forever for someone to ask.
  fn take_stuck(&mut self) -> Option<Task> {
    let waits = |task: &mut Task| task.state != State::Gone && task.awaiting != Some(SUSPENDED);
    self.parked.iter_mut().find_map(|slot| slot.take_if(waits))
  }

  /// The body of a parallel function left without a result.
  pub(crate) fn end_child(&mut self) -> Run {
    self.ending = Some(TestEvent::Waiting);
    Ok(())
  }

  /// Puts a task in a free place, whose number it returns.
  pub(super) fn place(&mut self, task: Option<Task>) -> Run<u32> {
    if let Some(id) = self.free.pop() {
      *self.slot(id)? = task;
      return Ok(id);
    }
    self.parked.try_reserve(1).map_err(|_| out_of_memory())?;
    self.parked.push(task);
    u32::try_from(self.parked.len() - 1).map_err(|_| out_of_memory())
  }

  pub(crate) fn take_claims(&mut self) -> Vec<Claim> {
    self.parked.iter_mut().flatten().filter_map(|task| task.claim.take()).map(|claim| *claim).collect()
  }

  /// Whether a task left while it waited for its turn. Then its number is free.
  pub(crate) fn forget(&mut self, id: u32) -> bool {
    let slot = self.parked.get_mut(id as usize);
    let gone = slot.is_some_and(|slot| slot.take_if(|task| task.state == State::Gone).is_some());
    if gone {
      self.free.push(id);
    }
    gone
  }

  /// The program does not wait for the time or the line of a task that left.
  pub(crate) fn skip_gone(&mut self) {
    while let Some(&Reverse((.., id))) = self.sleeping.peek()
      && self.forget(id)
    {
      self.sleeping.pop();
    }
    while let Some(&id) = self.reading.front()
      && self.forget(id)
    {
      self.reading.pop_front();
    }
    self.drop_left_jobs();
  }

  /// Nobody waits for the operations of the tasks that left.
  pub(crate) fn drop_left_jobs(&mut self) {
    if !std::mem::take(&mut self.any_left) || self.jobs.is_empty() {
      return;
    }
    let jobs: Vec<(i64, u32)> = self.jobs.iter().map(|(&number, &id)| (number, id)).collect();
    for (number, id) in jobs {
      if self.forget(id) {
        self.jobs.remove(&number);
        self.host.abandon(number);
      }
    }
  }

  pub(crate) fn is_reading(&self) -> bool {
    !self.reading.is_empty()
  }

  /// The next time that a task waits for.
  pub(crate) fn next_time(&self) -> Option<u64> {
    self.sleeping.peek().map(|&Reverse((time, ..))| time)
  }

  /// Moves the tasks whose time has come.
  pub(crate) fn wake(&mut self) {
    let now = self.clock.now();
    while let Some(&Reverse((time, _, id))) = self.sleeping.peek()
      && time <= now
    {
      self.sleeping.pop();
      self.ready.push_back(id);
    }
  }
}

impl Machine<'_> {
  /// The current call becomes a task, and its caller gets it.
  pub(crate) fn begin_task(&mut self, unheard: u32) -> Run {
    if self.tasks.callers.len() + self.task.frames.len() > MAX_CALLS {
      return Err(fail("Call depth exceeded"));
    }
    // The parameters are still in the caller, where the collector sees them.
    let promise = self.allocate(Object::Task(Promise::default()), Heap::record_cost(1))?;
    let base = self.task.base;
    let mut task = Task { pc: self.task.pc, promise: Some(promise), unheard, ..Task::default() };
    task.slots = self.task.slots.split_off(base);
    task.frames.push(Frame::default());
    self.leave_call(Value::record(promise))?;
    let id = self.tasks.place(None)?;
    if let Some(promise) = self.heap.promise_mut(promise) {
      promise.task = Some(id);
    }
    let caller = self.park(task)?;
    self.tasks.callers.push(caller);
    self.tasks.current = id;
    Ok(())
  }

  /// Puts another task in place of the current one, whose number it returns.
  pub(crate) fn park(&mut self, next: Task) -> Run<u32> {
    let current = self.tasks.current;
    let task = std::mem::replace(&mut self.task, next);
    *self.tasks.slot(current)? = Some(task);
    Ok(current)
  }

  /// The task returned from its first function.
  #[cold]
  pub(crate) fn end_task(&mut self, result: Value) -> Run {
    if self.task.generator.is_some() {
      return self.end_generator(result);
    }
    if self.is_child() && self.tasks.current == 0 {
      return self.give_result(Some(result));
    }
    let outside = || internal("return outside a function");
    let index = self.task.promise.ok_or_else(outside)?;
    let failed = self.task.unheard != 0 && result.unwrapped().0 == FAILURE_TAG as u8;
    let awaited = self.heap.promise_mut(index).ok_or_else(outside)?.awaited;
    if failed && !awaited {
      let (function, pc) = (self.task.unheard, self.task.pc);
      self.tasks.unheard.push(Unheard { promise: index, function, pc });
    }
    // A cancellation that came too late gets the result.
    self.settle(index, result, result.wrapped(SUCCESS_TAG as u8))?;
    self.tasks.free.push(self.tasks.current);
    self.next_task()
  }

  /// The task of this promise ended. `cancel` tells how to the ones that
  /// wanted to cancel it.
  pub(super) fn settle(&mut self, index: u32, result: Value, cancel: Value) -> Run {
    let promise = self.heap.promise_mut(index).ok_or_else(|| internal("not a task"))?;
    promise.result = Some(result);
    promise.task = None;
    promise.cancelled = None;
    let cancels = std::mem::take(&mut promise.cancels);
    for id in std::mem::take(&mut promise.waiting) {
      self.resume_with(id, result)?;
    }
    for index in cancels {
      self.settle(index, cancel, Value::default())?;
    }
    Ok(())
  }

  /// The task continues in its turn with the value that it awaits.
  pub(crate) fn resume_with(&mut self, id: u32, value: Value) -> Run {
    let task = self.tasks.slot(id)?.as_mut().ok_or_else(|| internal("a lost task"))?;
    task.stack.push(value);
    task.awaiting = None;
    task.arrived = true;
    self.tasks.ready.push_back(id);
    Ok(())
  }

  /// Other tasks always get a turn, even if this one has already ended.
  pub(crate) fn await_task(&mut self) -> Run {
    let task = self.pop()?;
    if self.must_leave() {
      return self.leave();
    }
    let promise = self.heap.promise_mut(task.object).ok_or_else(|| internal("not a task"))?;
    promise.awaited = true;
    let result = promise.result;
    if result.is_none() {
      promise.waiting.push(self.tasks.current);
      self.task.awaiting = Some(task.object);
    }
    let id = self.park(Task::default())?;
    if let Some(result) = result {
      self.resume_with(id, result)?;
    }
    self.next_task()
  }

  pub(crate) fn pause(&mut self) -> Run {
    if self.must_leave() {
      return self.leave();
    }
    let time = u64::try_from(self.pop()?.bits).unwrap_or(0).saturating_mul(1000);
    let due = self.tasks.clock.now().saturating_add(time);
    let id = self.park(Task::default())?;
    self.tasks.arrivals += 1;
    self.tasks.sleeping.push(Reverse((due, self.tasks.arrivals, id)));
    self.next_task()
  }

  /// The current task goes on when there is a line.
  pub(crate) fn read_line(&mut self) -> Run {
    if self.must_leave() {
      return self.leave();
    }
    let id = self.park(Task::default())?;
    self.tasks.reading.push_back(id);
    self.next_task()
  }

  /// Gives a line to the first task that waits for one. Without a limit of
  /// time it stays until there is a line.
  pub(crate) fn next_line(&mut self, wait: Option<Duration>) -> Run {
    self.tasks.skip_gone();
    let Some(&id) = self.tasks.reading.front() else { return Ok(()) };
    let line = match wait {
      Some(wait) => self.io.poll_line(LINE_LIMIT, wait),
      None => Some(self.io.read_line(LINE_LIMIT)),
    };
    let Some(line) = line else { return Ok(()) };
    self.tasks.reading.pop_front();
    let value = self.line_value(line)?;
    self.resume_with(id, value)
  }

  /// Runs the caller of the current task, or the next one that can go on. The
  /// current one is already parked or free.
  pub(crate) fn next_task(&mut self) -> Run {
    if self.is_interrupted() {
      self.show_waiting()?;
      return Err(fail("Interrupted"));
    }
    let id = loop {
      let id = match self.tasks.callers.pop() {
        Some(id) => id,
        None => match self.next_ready()? {
          Some(id) => id,
          None if self.tasks.leaving && self.tasks.given.is_none() => {
            return Err(Failure(Box::new(Cause::End)));
          }
          None if self.tasks.ending.is_some() => return self.finish(),
          None => {
            self.show_waiting()?;
            return Err(fail("This waits for a task that can never end"));
          }
        },
      };
      if self.tasks.slot(id)?.as_ref().is_none_or(|task| task.state != State::Parting) {
        break id;
      }
      self.part(id)?;
    };
    self.task = self.tasks.slot(id)?.take().ok_or_else(|| internal("a lost task"))?;
    self.arrive();
    self.tasks.current = id;
    self.remind();
    if self.task.claim.is_some() {
      return self.accept();
    }
    if self.task.foreign.is_some() { self.end_foreign() } else { Ok(()) }
  }

  fn next_ready(&mut self) -> Run<Option<u32>> {
    self.tasks.turns += 1;
    if self.tasks.turns == TURNS {
      self.tasks.turns = 0;
      self.tasks.wake();
      self.next_line(Some(Duration::ZERO))?;
      self.receive(Duration::ZERO)?;
      self.take_mail()?;
    }
    if self.link.is_some() {
      return match self.tasks.ready.pop_front() {
        Some(id) if !self.tasks.forget(id) => Ok(Some(id)),
        _ => self.next_ready_shared(),
      };
    }
    loop {
      self.leave_if_asked()?;
      while let Some(id) = self.tasks.ready.pop_front() {
        if !self.tasks.forget(id) {
          return Ok(Some(id));
        }
      }
      self.tasks.skip_gone();
      let time = self.tasks.next_time();
      if !self.tasks.jobs.is_empty() {
        self.wait_for_host(time)?;
        self.tasks.wake();
        continue;
      }
      let reads = self.tasks.is_reading();
      match (&mut self.tasks.clock, time) {
        (_, None) if !reads => return Ok(None),
        // The time of a test does not pass while it reads.
        (_, None) | (Clock::False(_), _) if reads => self.next_line(self.tasks.leave.map(|_| NAP))?,
        (Clock::False(now), _) => *now = time.unwrap_or(0).max(*now),
        // Only a program with parallel tasks has it.
        (Clock::Shared(_), _) => return Err(internal("a shared clock without threads")),
        (Clock::Real(start), _) => {
          let left = Duration::from_micros(time.unwrap_or(0)).saturating_sub(start.elapsed()).min(NAP);
          match reads {
            true => self.next_line(Some(left))?,
            false => std::thread::sleep(left),
          }
          if self.is_interrupted() {
            self.show_waiting()?;
            return Err(fail("Interrupted"));
          }
        }
      }
      self.tasks.wake();
    }
  }

  /// Someone asked the program to leave.
  pub(crate) fn leave_if_asked(&mut self) -> Run {
    if self.tasks.leave.is_some_and(|leave| leave.load(Ordering::Relaxed)) && !self.tasks.leaving {
      self.leave_all()?;
    }
    Ok(())
  }

  /// An error of the event loop points to where the main code waits.
  pub(crate) fn show_waiting(&mut self) -> Run {
    if let Some(main) = self.tasks.slot(0)?.take() {
      self.task = main;
      self.tasks.current = 0;
    }
    Ok(())
  }

  /// The main code ends, but the program waits for the other tasks.
  pub(crate) fn end_main(&mut self, event: TestEvent) -> Run {
    if self.tasks.current != 0 {
      return Err(internal("a task ended the program"));
    }
    self.tasks.ending = Some(event);
    if self.tasks.parked.len() == 1 {
      return self.finish();
    }
    self.next_task()
  }

  /// No task can go on. The first error that nobody awaited stops the program.
  fn finish(&mut self) -> Run {
    let tasks = &mut self.tasks;
    for lost in &tasks.unheard {
      let Some(promise) = self.heap.promise_mut(lost.promise) else { continue };
      let (false, Some(result)) = (promise.awaited, promise.result) else { continue };
      let function = lost.function.saturating_sub(1) as usize;
      self.task = Task { pc: lost.pc, stack: vec![result], ..Task::default() };
      self.task.frames.push(Frame::default());
      tasks.is_unheard = true;
      tasks.unheard.clear();
      return self.call(function, 0, None, false);
    }
    if !tasks.leaving
      && let Some(stuck) = tasks.take_stuck()
    {
      self.task = stuck;
      return Err(fail("This waits for a task that can never end"));
    }
    if let Some(event) = tasks.ending
      && event != TestEvent::Waiting
    {
      self.event = event;
    }
    Err(Failure(Box::new(Cause::End)))
  }

  /// A stop goes to the block of a test that expects it, in any task. The
  /// others end, as they would in a program.
  pub(crate) fn find_expect(&mut self) {
    let expects = |task: &Task| task.handlers.iter().any(|handler| matches!(handler, Handler::Expect(_)));
    if expects(&self.task) {
      return;
    }
    let found = self.tasks.parked.iter().position(|task| task.as_ref().is_some_and(expects));
    let Some(index) = found else { return };
    let Some(task) = self.tasks.parked.get_mut(index).and_then(Option::take) else { return };
    self.task = task;
    self.end_launched();
    self.drop_claims();
    self.break_owned();
    let tasks = &mut self.tasks;
    // The number of a task fits in 32 bits, as place checks.
    tasks.current = index as u32;
    tasks.callers.clear();
    tasks.ready.clear();
    tasks.sleeping.clear();
    tasks.reading.clear();
    tasks.free.clear();
    for (id, task) in tasks.parked.iter_mut().enumerate().skip(1) {
      let lost = task.take().and_then(|task| task.promise);
      if let Some(promise) = lost.and_then(|index| self.heap.promise_mut(index)) {
        promise.task = None;
      }
      if id != index {
        tasks.free.push(id as u32);
      }
    }
  }

  /// Marks what every task uses.
  pub(crate) fn mark_tasks(&mut self) {
    let heap = &mut self.heap;
    self.tasks.unheard.retain(|lost| heap.promise_mut(lost.promise).is_some_and(|promise| !promise.awaited));
    for lost in &self.tasks.unheard {
      heap.mark(&[Value::record(lost.promise)]);
    }
    // Nobody can ask one of these again if the collector does not find it.
    let mut idle = Vec::new();
    for (id, task) in self.tasks.parked.iter().enumerate() {
      match task {
        Some(task) if task.generator.is_some() && task.awaiting == Some(SUSPENDED) => idle.push(id),
        Some(task) => mark_task(heap, task),
        None => {}
      }
    }
    mark_task(heap, &self.task);
    heap.mark(&self.globals);
    heap.mark(self.tasks.given.as_slice());
    loop {
      heap.trace();
      let before = idle.len();
      idle.retain(|&id| {
        let task = self.tasks.parked.get(id).and_then(Option::as_ref);
        let found = task.filter(|task| task.promise.is_some_and(|promise| heap.is_marked(promise)));
        found.inspect(|task| mark_task(heap, task)).is_none()
      });
      if idle.len() == before {
        break;
      }
    }
    for id in idle {
      if let Some(task) = self.tasks.parked.get_mut(id) {
        *task = None;
      }
      // The number of a task fits in 32 bits, as place checks.
      self.tasks.free.push(id as u32);
    }
  }
}

fn mark_task(heap: &mut Heap<'_>, task: &Task) {
  heap.mark(&task.stack);
  heap.mark(&task.slots);
  heap.mark(&task.fields);
  let asked = task.generator.iter().flat_map(|generator| generator.asked.iter().chain(&generator.output));
  for &promise in task.promise.iter().chain(&task.owned).chain(asked) {
    heap.mark(&[Value::record(promise)]);
  }
}
