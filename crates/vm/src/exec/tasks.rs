//! The event loop. One task runs at a time, and only `.await` changes it.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use peak_bytecode::program::{FAILURE_TAG, MAX_CALLS, TestEvent};

use crate::exec::streams::LINE_LIMIT;
use crate::heap::{Heap, Object, Promise};
use crate::machine::{Cause, Failure, Frame, Handler, Machine, Run, Task, fail, internal, out_of_memory};
use crate::value::Value;

/// Tasks that run before looking at the clock, so that they cannot stop the
/// ones that sleep.
const TURNS: u32 = 64;
/// The longest sleep without looking at `interrupted`.
const NAP: Duration = Duration::from_millis(50);

pub(crate) enum Clock {
  Real(Instant),
  /// The time of a test, which passes when nothing else can run.
  False(u64),
}

impl Clock {
  pub fn real() -> Self {
    Self::Real(Instant::now())
  }

  /// Microseconds since the start.
  fn now(&self) -> u64 {
    match self {
      Self::Real(start) => u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX),
      Self::False(now) => *now,
    }
  }
}

/// A task that failed and that nobody has awaited yet.
struct Unheard {
  promise: u32,
  /// The function that stops with its error, plus one.
  function: u32,
  pc: usize,
}

pub(crate) struct Tasks {
  /// The ones that do not run now, by number. The main code is the first one.
  parked: Vec<Option<Task>>,
  free: Vec<u32>,
  current: u32,
  /// They started the current one, which has not reached an `.await`.
  callers: Vec<u32>,
  ready: VecDeque<u32>,
  /// The time and the order in which each one arrived.
  sleeping: BinaryHeap<Reverse<(u64, u64, u32)>>,
  arrivals: u64,
  /// The ones that wait for a line of the input, in order.
  reading: VecDeque<u32>,
  turns: u32,
  clock: Clock,
  unheard: Vec<Unheard>,
  /// The main code ended, and this is what it tells the runner.
  ending: Option<TestEvent>,
  /// The program is showing the error of an unheard task.
  pub is_unheard: bool,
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
      unheard: Vec::new(),
      ending: None,
      is_unheard: false,
    }
  }

  fn slot(&mut self, id: u32) -> Run<&mut Option<Task>> {
    self.parked.get_mut(id as usize).ok_or_else(|| internal("unknown task"))
  }

  /// Moves the tasks whose time has come.
  fn wake(&mut self) {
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
    let id = match self.tasks.free.pop() {
      Some(id) => id,
      None => {
        self.tasks.parked.try_reserve(1).map_err(|_| out_of_memory())?;
        self.tasks.parked.push(None);
        u32::try_from(self.tasks.parked.len() - 1).map_err(|_| out_of_memory())?
      }
    };
    let caller = self.park(task)?;
    self.tasks.callers.push(caller);
    self.tasks.current = id;
    Ok(())
  }

  /// Puts another task in place of the current one, whose number it returns.
  fn park(&mut self, next: Task) -> Run<u32> {
    let current = self.tasks.current;
    let task = std::mem::replace(&mut self.task, next);
    *self.tasks.slot(current)? = Some(task);
    Ok(current)
  }

  /// The task returned from its first function.
  #[cold]
  pub(crate) fn end_task(&mut self, result: Value) -> Run {
    let outside = || internal("return outside a function");
    let index = self.task.promise.ok_or_else(outside)?;
    let promise = self.heap.promise_mut(index).ok_or_else(outside)?;
    promise.result = Some(result);
    let waiting = std::mem::take(&mut promise.waiting);
    let failed = self.task.unheard != 0 && result.unwrapped().0 == FAILURE_TAG as u8;
    if failed && !promise.awaited {
      let (function, pc) = (self.task.unheard, self.task.pc);
      self.tasks.unheard.push(Unheard { promise: index, function, pc });
    }
    for id in waiting {
      self.resume_with(id, result)?;
    }
    self.tasks.free.push(self.tasks.current);
    self.next_task()
  }

  /// The task continues in its turn with the value that it awaits.
  fn resume_with(&mut self, id: u32, value: Value) -> Run {
    let task = self.tasks.slot(id)?.as_mut().ok_or_else(|| internal("a lost task"))?;
    task.stack.push(value);
    self.tasks.ready.push_back(id);
    Ok(())
  }

  /// Other tasks always get a turn, even if this one has already ended.
  pub(crate) fn await_task(&mut self) -> Run {
    let task = self.pop()?;
    let promise = self.heap.promise_mut(task.object).ok_or_else(|| internal("not a task"))?;
    promise.awaited = true;
    let result = promise.result;
    if result.is_none() {
      promise.waiting.push(self.tasks.current);
    }
    let id = self.park(Task::default())?;
    if let Some(result) = result {
      self.resume_with(id, result)?;
    }
    self.next_task()
  }

  pub(crate) fn pause(&mut self) -> Run {
    let time = u64::try_from(self.pop()?.bits).unwrap_or(0).saturating_mul(1000);
    let due = self.tasks.clock.now().saturating_add(time);
    let id = self.park(Task::default())?;
    self.tasks.arrivals += 1;
    self.tasks.sleeping.push(Reverse((due, self.tasks.arrivals, id)));
    self.next_task()
  }

  /// The current task goes on when there is a line.
  pub(crate) fn read_line(&mut self) -> Run {
    let id = self.park(Task::default())?;
    self.tasks.reading.push_back(id);
    self.next_task()
  }

  /// Gives a line to the first task that waits for one. Without a limit of
  /// time it stays until there is a line.
  fn next_line(&mut self, wait: Option<Duration>) -> Run {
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
  /// place of the current one is already free.
  fn next_task(&mut self) -> Run {
    if self.interrupted.load(Ordering::Relaxed) {
      self.show_waiting()?;
      return Err(fail("Interrupted"));
    }
    let id = match self.tasks.callers.pop() {
      Some(id) => id,
      None => match self.next_ready()? {
        Some(id) => id,
        None if self.tasks.ending.is_some() => return self.finish(),
        None => {
          self.show_waiting()?;
          return Err(fail("This waits for a task that can never end"));
        }
      },
    };
    self.task = self.tasks.slot(id)?.take().ok_or_else(|| internal("a lost task"))?;
    self.tasks.current = id;
    Ok(())
  }

  fn next_ready(&mut self) -> Run<Option<u32>> {
    self.tasks.turns += 1;
    if self.tasks.turns == TURNS {
      self.tasks.turns = 0;
      self.tasks.wake();
      self.next_line(Some(Duration::ZERO))?;
    }
    while self.tasks.ready.is_empty() {
      let time = self.tasks.sleeping.peek().map(|&Reverse((time, ..))| time);
      let reads = !self.tasks.reading.is_empty();
      match (&mut self.tasks.clock, time) {
        (_, None) if !reads => return Ok(None),
        // The time of a test does not pass while it reads.
        (_, None) | (Clock::False(_), _) if reads => self.next_line(None)?,
        (Clock::False(now), _) => *now = time.unwrap_or(0).max(*now),
        (Clock::Real(start), _) => {
          let left = Duration::from_micros(time.unwrap_or(0)).saturating_sub(start.elapsed()).min(NAP);
          match reads {
            true => self.next_line(Some(left))?,
            false => std::thread::sleep(left),
          }
          if self.interrupted.load(Ordering::Relaxed) {
            self.show_waiting()?;
            return Err(fail("Interrupted"));
          }
        }
      }
      self.tasks.wake();
    }
    Ok(self.tasks.ready.pop_front())
  }

  /// An error of the event loop points to where the main code waits.
  fn show_waiting(&mut self) -> Run {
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

  /// Every task ended. The first error that nobody awaited stops the program.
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
    let tasks = &mut self.tasks;
    // The number of a task fits in 32 bits, as begin_task checks.
    tasks.current = index as u32;
    tasks.callers.clear();
    tasks.ready.clear();
    tasks.sleeping.clear();
    tasks.reading.clear();
    tasks.free.clear();
    for (id, task) in tasks.parked.iter_mut().enumerate().skip(1) {
      *task = None;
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
    for task in self.tasks.parked.iter().flatten().chain([&self.task]) {
      heap.mark(&task.stack);
      heap.mark(&task.slots);
      heap.mark(&task.fields);
      if let Some(promise) = task.promise {
        heap.mark(&[Value::record(promise)]);
      }
    }
  }
}
