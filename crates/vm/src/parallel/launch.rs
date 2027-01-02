//! What a machine does with parallel tasks: it starts them, gets their results
//! and, if it is one of them, runs until it waits for something.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use peak_bytecode::program::{FAILURE_TAG, SUCCESS_TAG, TestEvent};

use super::mail::{Mail, Message, Outcome};
use super::parcel::{Names, Parcel, Problem, Unpacked};
use super::runtime::{Runtime, Turn};
use super::share::Claims;
use crate::exec::tasks::{Clock, NAP};
use crate::io::StdIo;
use crate::machine::{
  Cause, Failure, Handler, Machine, Run, SUSPENDED, State, Task, fail, internal, out_of_memory,
};
use crate::value::{Kind, Value};

/// How many places an error names.
const PLACES: usize = 4;
/// How often it looks at the input.
const LOOK: Duration = Duration::from_millis(10);

/// What tells a machine to look around, in each turn of a loop.
pub(crate) enum Attention<'a> {
  /// Someone interrupted the program.
  Main(&'a AtomicBool),
  Mail(Arc<Mail<'a>>),
}

/// Who waits for a parallel task.
struct Parent<'a> {
  mail: Arc<Mail<'a>>,
  job: u64,
}

/// A parallel task that this machine started.
struct Launched<'a> {
  /// The task that waits for it.
  task: u32,
  mail: Arc<Mail<'a>>,
}

/// Only a program with parallel tasks has it.
pub(crate) struct Link<'a> {
  pub runtime: Arc<Runtime<'a>>,
  mail: Arc<Mail<'a>>,
  parent: Option<Parent<'a>>,
  launched: HashMap<u64, Launched<'a>>,
  /// What it runs, before its first turn.
  start: Option<(u32, Parcel)>,
  /// The output goes to an `assert.prints` of who started it.
  forwards: bool,
  /// It waits, so its next turn looks for a task.
  waits: bool,
  cancelled: bool,
  pub claims: Claims,
}

impl<'a> Link<'a> {
  pub fn main(runtime: Arc<Runtime<'a>>) -> Self {
    let mail = runtime.new_mail();
    Self::new(runtime, mail, None)
  }

  fn new(runtime: Arc<Runtime<'a>>, mail: Arc<Mail<'a>>, parent: Option<Parent<'a>>) -> Self {
    Self {
      runtime,
      mail,
      parent,
      launched: HashMap::new(),
      start: None,
      forwards: false,
      waits: false,
      cancelled: false,
      claims: Claims::default(),
    }
  }

  pub fn waits_for_others(&self) -> bool {
    !self.launched.is_empty()
  }
}

fn stop(cause: Cause) -> Failure {
  Failure(Box::new(cause))
}

pub(super) fn lost() -> Failure {
  internal("a parallel task outside its runtime")
}

impl<'a> Machine<'a> {
  pub(super) fn link(&mut self) -> Run<&mut Link<'a>> {
    self.link.as_deref_mut().ok_or_else(lost)
  }

  pub fn is_child(&self) -> bool {
    self.link.as_ref().is_some_and(|link| link.parent.is_some())
  }

  pub fn mail(&self) -> Option<Arc<Mail<'a>>> {
    self.link.as_ref().map(|link| Arc::clone(&link.mail))
  }

  pub fn number(&self) -> u64 {
    self.link.as_ref().map_or(0, |link| link.mail.id)
  }

  /// The current task waits for a function that runs in another thread.
  pub(crate) fn launch(&mut self, function: u32) -> Run {
    if self.must_leave() {
      return self.leave();
    }
    let code = self.code;
    let count = code.functions.get(function as usize).map_or(0, |code| code.parameters as usize);
    let from = self.top_start(count)?;
    let values = self.task.stack.split_off(from);
    let parcel = self.pack(&values, Some(function))?;
    let id = self.park(Task::default())?;
    self.tasks.slot(id)?.as_mut().ok_or_else(lost)?.launched = true;
    let forwards = self.captures > 0 || self.link()?.forwards;
    let (test, globals) = (self.test, self.globals.len());
    let link = self.link()?;
    let runtime = Arc::clone(&link.runtime);
    let mail = runtime.new_mail();
    let job = mail.id;
    link.launched.insert(job, Launched { task: id, mail: Arc::clone(&mail) });
    let parent = Parent { mail: Arc::clone(&link.mail), job };
    let mut inner = Link::new(Arc::clone(&runtime), Arc::clone(&mail), Some(parent));
    inner.start = Some((function, parcel));
    inner.forwards = forwards;
    let clock = Clock::Shared(Arc::clone(&runtime.time));
    let io = Box::new(StdIo::new());
    let mut child = Machine::new(code, globals, io, Attention::Mail(mail), (test, 0), clock);
    child.link = Some(Box::new(inner));
    child.ring_when_ready();
    runtime.start(Box::new(child));
    self.next_task()
  }

  /// The host wakes this machine when it has a reply.
  pub(crate) fn ring_when_ready(&mut self) {
    if let Some(link) = &self.link {
      let (bell, id) = (Arc::clone(&link.runtime.bell), link.mail.id);
      self.tasks.host.notify(Arc::new(move || bell.ring(Some(id))));
    }
  }

  pub(crate) fn pack(&mut self, values: &[Value], runs: Option<u32>) -> Run<Parcel> {
    let numbers = Arc::clone(&self.link()?.runtime.numbers);
    let names = Names { code: self.code, globals: &self.globals, numbers: &numbers };
    Parcel::pack(&mut self.heap, &names, values, runs).map_err(|problem| match problem {
      Problem::Task => internal("a task cannot go to another thread"),
      Problem::Full => out_of_memory(),
    })
  }

  /// The caller names the values before the next collection.
  pub(crate) fn unpack(&mut self, parcel: Parcel) -> Run<Vec<Value>> {
    let Unpacked { values, globals } = parcel.unpack(&mut self.heap).map_err(|_| out_of_memory())?;
    for (global, value) in globals {
      let own = self.globals.get_mut(global as usize).ok_or_else(lost)?;
      // A constant that is already here is the same one.
      if own.kind == Kind::Uninitialized {
        *own = value;
      }
    }
    Ok(values)
  }

  /// The first turn: the arguments and the global variables arrive.
  fn begin(&mut self, function: u32, parcel: Parcel) -> Run {
    let code = self.code;
    let body = *code.functions.get(function as usize).ok_or_else(lost)?;
    let cost = parcel.cost();
    let mut values = self.unpack(parcel)?;
    values.resize(body.slots as usize, Value::default());
    self.task.slots = values;
    self.task.stack.reserve(body.operands);
    self.task.pc = body.entry as usize;
    if self.heap.is_over(cost) {
      self.collect();
    }
    Ok(())
  }

  /// Runs a parallel task until it waits, it ends or others need the thread.
  pub(crate) fn take_turn(&mut self) -> Turn {
    if std::mem::take(&mut self.hosted)
      && let Some(link) = &self.link
    {
      link.runtime.leave_host();
    }
    let mut next = match self.link().map(|link| (link.start.take(), std::mem::take(&mut link.waits))) {
      Ok((Some((function, parcel)), _)) => self.begin(function, parcel),
      Ok((None, true)) => self.next_task(),
      Ok(_) => Ok(()),
      Err(failure) => Err(failure),
    };
    loop {
      let failure = match next {
        Ok(()) => match self.steps() {
          Ok(()) => continue,
          Err(failure) => failure,
        },
        Err(failure) => failure,
      };
      next = match *failure.0 {
        Cause::Attention => match self.attend() {
          Ok(true) => return Turn::Again,
          done => done.map(|_| ()),
        },
        Cause::Idle => {
          if let Ok(link) = self.link() {
            link.waits = true;
          }
          return Turn::Waits { due: self.next_due(), host: !self.tasks.jobs.is_empty() };
        }
        Cause::Killed => {
          self.end_launched();
          self.let_go();
          return Turn::Ended;
        }
        Cause::End => {
          let outcome = self.child_outcome();
          return self.tell(outcome);
        }
        cause => match self.recover(stop(cause)) {
          Ok(()) => Ok(()),
          Err(failure) => {
            self.end_launched();
            let mut message = self.message_of(failure);
            message.extend_from_slice(self.place().as_bytes());
            return self.tell(Outcome::Stopped(message));
          }
        },
      };
    }
  }

  /// Where it stopped, in the code of the program if it can be.
  fn place(&self) -> String {
    self
      .place_in(std::iter::once(self.task.pc).chain(self.calls()))
      .map_or_else(String::new, |(place, _)| format!(" ({place})"))
  }

  /// Also whether it is in the code of the program.
  fn place_of(&self, task: &Task) -> Option<(String, bool)> {
    let calls = task.frames.iter().skip(1).rev().map(|frame| frame.return_pc as usize);
    self.place_in(std::iter::once(task.pc).chain(calls))
  }

  fn place_in(&self, calls: impl Iterator<Item = usize>) -> Option<(String, bool)> {
    let link = self.link.as_ref()?;
    let places: Vec<_> = calls
      .filter_map(|pc| self.code.offsets.get(pc.checked_sub(1)?))
      .filter_map(|&offset| link.runtime.program.find_position(offset as usize))
      .collect();
    let own = places.iter().find(|place| !place.path.starts_with(b"<"));
    let place = own.or(places.first())?;
    let text = format!("{}:{}:{}", String::from_utf8_lossy(place.path), place.line, place.column);
    Some((text, own.is_some()))
  }

  /// Where the tasks of this machine wait for others.
  pub(crate) fn waiting_places(&mut self) -> Vec<String> {
    let waits = self.tasks.parked.iter().flatten().filter(|task| task.state != State::Gone && !task.launched);
    waits.filter_map(|task| self.place_of(task)).filter(|(_, own)| *own).map(|(place, _)| place).collect()
  }

  fn stuck(&mut self) -> Failure {
    let mut places = self.waiting_places();
    places.extend(self.link.iter().flat_map(|link| link.runtime.places()));
    // The main code goes first, and the error already points to it.
    let main = self.tasks.slot(0).is_ok_and(|task| task.is_some());
    let mut places = places.split_off(usize::from(main).min(places.len()));
    places.sort();
    places.dedup();
    let mut message = "Every task waits for another one, so nobody can go on".to_owned();
    if !places.is_empty() {
      let more = if places.len() > PLACES { ", and others" } else { "" };
      places.truncate(PLACES);
      message.push_str(&format!(". They wait at {}{more}", places.join(", ")));
    }
    let expects = |task: &Task| task.handlers.iter().any(|handler| matches!(handler, Handler::Expect(_)));
    // The block of a test that expects it ends the other tasks.
    if main && !self.tasks.parked.iter().flatten().any(expects) {
      let _ = self.show_waiting();
    }
    fail(&message)
  }

  fn child_outcome(&mut self) -> Outcome {
    let Some(result) = self.tasks.given.take() else { return Outcome::Cancelled };
    match self.pack(&[result], None) {
      Ok(parcel) => Outcome::Result(parcel),
      Err(_) => Outcome::Stopped(b"Out of memory".to_vec()),
    }
  }

  fn tell(&mut self, outcome: Outcome) -> Turn {
    self.let_go();
    if let Some(link) = &self.link
      && let Some(parent) = &link.parent
    {
      link.runtime.send(&parent.mail, Message::Done { job: parent.job, outcome });
    }
    Turn::Ended
  }

  /// Nobody can get the results of what this machine started.
  pub(crate) fn end_launched(&mut self) {
    if let Some(link) = self.link.as_deref_mut() {
      for launched in std::mem::take(&mut link.launched).into_values() {
        link.runtime.send(&launched.mail, Message::End);
      }
    }
  }

  /// Something asked for attention in a loop. Whether others need the thread.
  fn attend(&mut self) -> Run<bool> {
    let link = self.link()?;
    link.mail.attention.store(false, Ordering::Relaxed);
    if link.runtime.is_stopped() {
      return Err(stop(Cause::Killed));
    }
    self.take_mail()?;
    let cancelled = self.link()?.cancelled;
    let runs = matches!(self.task.state, State::Running | State::Leaving);
    if cancelled && runs {
      // What is open closes at the next `.await`.
      self.task.state = State::Leaving;
      if !self.task.held && self.task.guards == 0 {
        self.leave()?;
      }
    }
    Ok(self.link()?.runtime.is_busy())
  }

  /// A task that runs after the cancellation leaves in its next loop too.
  pub(crate) fn remind(&self) {
    if let Some(link) = &self.link
      && link.cancelled
    {
      link.mail.attention.store(true, Ordering::Relaxed);
    }
  }

  pub(crate) fn take_mail(&mut self) -> Run {
    let Some(link) = &self.link else { return Ok(()) };
    let mut ended = false;
    for message in link.mail.take() {
      match message {
        Message::Done { job, outcome } => self.receive_result(job, outcome)?,
        Message::Output(text) => self.print(&text)?,
        Message::Given { ticket, cell, gift } => self.receive_gift(ticket, &cell, gift)?,
        Message::Cancel => {
          self.link()?.cancelled = true;
          self.leave_all()?;
        }
        // The other messages can have something to give back.
        Message::End => ended = true,
      }
    }
    if ended { Err(stop(Cause::Killed)) } else { Ok(()) }
  }

  fn print(&mut self, text: &[u8]) -> Run {
    if self.captures > 0 {
      self.output.try_reserve(text.len()).map_err(|_| out_of_memory())?;
      self.output.extend_from_slice(text);
    } else if !self.forward(text) {
      let _ = self.io.write_out(text);
    }
    Ok(())
  }

  /// Whether the text goes to who started this machine.
  pub(crate) fn forward(&self, text: &[u8]) -> bool {
    let Some(link) = self.link.as_ref().filter(|link| link.forwards) else { return false };
    let Some(parent) = &link.parent else { return false };
    link.runtime.send(&parent.mail, Message::Output(text.to_vec()));
    true
  }

  /// The task that waited gets a `Result` with a `TaskError`.
  fn receive_result(&mut self, job: u64, outcome: Outcome) -> Run {
    let Some(launched) = self.link()?.launched.remove(&job) else { return Ok(()) };
    let id = launched.task;
    let task = self.tasks.slot(id)?.as_mut().ok_or_else(lost)?;
    task.launched = false;
    let value = match outcome {
      Outcome::Result(parcel) => {
        if self.heap.is_over(parcel.cost()) {
          self.collect();
        }
        let values = self.unpack(parcel)?;
        values.first().copied().unwrap_or_default().wrapped(SUCCESS_TAG as u8)
      }
      // The variants of `TaskError`.
      Outcome::Stopped(message) => self.new_text(message)?.wrapped(0).wrapped(FAILURE_TAG as u8),
      Outcome::Cancelled => {
        let task = self.tasks.slot(id)?.as_mut().ok_or_else(lost)?;
        if task.state == State::Leaving {
          task.state = State::Waiting;
          task.awaiting = Some(SUSPENDED);
          return self.remove(id);
        }
        Value::default().wrapped(1).wrapped(FAILURE_TAG as u8)
      }
    };
    self.resume_with(id, value)
  }

  /// Asks the thread of a task to leave. The task waits until it does.
  pub(crate) fn cancel_launched(&mut self, id: u32) {
    if let Some(link) = &self.link
      && let Some(launched) = link.launched.values().find(|launched| launched.task == id)
    {
      link.runtime.send(&launched.mail, Message::Cancel);
    }
  }

  /// The next task that can go on, in a program with parallel ones. None if
  /// nobody can.
  pub(crate) fn next_ready_shared(&mut self) -> Run<Option<u32>> {
    loop {
      self.take_mail()?;
      self.leave_if_asked()?;
      self.tasks.wake();
      self.expire()?;
      self.receive(Duration::ZERO)?;
      if self.tasks.is_reading() {
        self.next_line(Some(Duration::ZERO))?;
      }
      while let Some(id) = self.tasks.ready.pop_front() {
        if !self.tasks.forget(id) {
          return Ok(Some(id));
        }
      }
      self.tasks.skip_gone();
      let (due, host, reads) = (self.next_due(), !self.tasks.jobs.is_empty(), self.tasks.is_reading());
      let link = self.link()?;
      // Only the runtime knows if someone else can still answer a claim.
      if due.is_none() && !host && !reads && !link.waits_for_others() && link.claims.is_empty() {
        return Ok(None);
      }
      if link.parent.is_some() {
        return Err(stop(Cause::Idle));
      }
      if reads {
        // The time of a test must not jump while it reads.
        link.mail.wait(LOOK);
      } else {
        link.runtime.wait(&link.mail, due, host, NAP);
      }
      if self.link()?.runtime.is_stopped() {
        return Err(internal("a thread failed"));
      }
      if self.link()?.runtime.take_stuck() {
        return Err(self.stuck());
      }
      if self.is_interrupted() {
        self.show_waiting()?;
        return Err(fail("Interrupted"));
      }
    }
  }

  /// The body of a parallel function returned.
  pub(crate) fn give_result(&mut self, result: Option<Value>) -> Run {
    self.tasks.given = result;
    self.end_main(TestEvent::Waiting)
  }
}
