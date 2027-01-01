//! The threads that run the parallel tasks. There are as many as processors,
//! and a task that waits has none. Another thread watches the time.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::Scope;
use std::time::{Duration, Instant};

use peak_bytecode::program::Program;

use super::cell::{Cell, Notice};
use super::clock::Time;
use super::lock;
use super::mail::{Mail, Message};
use super::regions::Numbers;
use crate::machine::Machine;

/// How long a task runs while others wait for a thread.
const SLICE: Duration = Duration::from_millis(10);
/// How often the time of a test follows the real one while the host works.
const TICK: Duration = Duration::from_millis(5);
/// The time of a test stops while a task works, but not for longer than this:
/// the task may be waiting for someone that cancels it at some time.
const PATIENCE: Duration = Duration::from_millis(50);
/// The longest wait of the thread that watches the time.
const LONG: Duration = Duration::from_secs(60);

/// What a machine does after its turn.
pub(crate) enum Turn {
  /// It goes on after the others.
  Again,
  /// It waits for a message, and for this time if there is one.
  Waits {
    due: Option<u64>,
    host: bool,
  },
  Ended,
}

/// Wakes the thread that watches the time. The threads of the host use it too,
/// with the number of the machine that has a reply.
#[derive(Default)]
pub(crate) struct Bell {
  rung: Mutex<(Vec<u64>, bool)>,
  waiting: Condvar,
}

impl Bell {
  pub fn ring(&self, machine: Option<u64>) {
    let mut rung = lock(&self.rung);
    rung.0.extend(machine);
    rung.1 = true;
    self.waiting.notify_one();
  }

  fn wait(&self, time: Duration) -> Vec<u64> {
    let mut rung = lock(&self.rung);
    if !rung.1 {
      rung = self.waiting.wait_timeout(rung, time).unwrap_or_else(PoisonError::into_inner).0;
    }
    rung.1 = false;
    std::mem::take(&mut rung.0)
  }
}

#[derive(Default)]
struct State<'a> {
  ready: VecDeque<Box<Machine<'a>>>,
  mails: HashMap<u64, Arc<Mail<'a>>>,
  /// The time and the machine that waits for it.
  timers: BinaryHeap<Reverse<(u64, u64)>>,
  /// The next time of each machine, which is in `timers` only once.
  alarms: HashMap<u64, u64>,
  /// Since when each machine runs.
  running: HashMap<u64, Instant>,
  workers: usize,
  idle: usize,
  last: u64,
  /// The machines that do not wait, with the one of the main thread.
  active: usize,
  /// The ones that wait for a file or a process. One can stop waiting before
  /// the thread that left it there counts it, so this can go below zero.
  hosted: i64,
  /// The machine of the main thread, while it waits.
  resting: Option<u64>,
  /// Nobody can go on.
  stuck: bool,
  stopped: bool,
}

pub(crate) struct Runtime<'a> {
  pub program: &'a Program,
  pub numbers: Arc<Numbers>,
  pub time: Arc<Time>,
  pub bell: Arc<Bell>,
  state: Mutex<State<'a>>,
  work: Condvar,
  limit: usize,
}

impl<'a> Runtime<'a> {
  pub fn new(program: &'a Program, is_test: bool) -> Self {
    Self {
      program,
      numbers: Arc::new(Numbers::new()),
      time: Arc::new(Time::new(is_test)),
      bell: Arc::default(),
      state: Mutex::new(State { active: 1, ..State::default() }),
      work: Condvar::new(),
      limit: std::thread::available_parallelism().map_or(1, usize::from),
    }
  }

  pub fn new_mail(&self) -> Arc<Mail<'a>> {
    let mut state = lock(&self.state);
    state.last += 1;
    let mail = Mail::new(state.last);
    state.mails.insert(mail.id, Arc::clone(&mail));
    mail
  }

  pub fn is_stopped(&self) -> bool {
    lock(&self.state).stopped
  }

  pub fn start(&self, machine: Box<Machine<'a>>) {
    self.wake(&mut lock(&self.state), machine);
  }

  /// A machine that did not run has something to do.
  fn wake(&self, state: &mut State<'a>, machine: Box<Machine<'a>>) {
    state.active += 1;
    self.enqueue(state, machine);
  }

  /// The main thread is going to run, even if it has not noticed yet.
  fn wake_main(state: &mut State<'a>, id: u64) {
    if state.resting == Some(id) {
      state.resting = None;
      state.active += 1;
    }
  }

  fn enqueue(&self, state: &mut State<'a>, machine: Box<Machine<'a>>) {
    if state.stopped {
      return;
    }
    state.ready.push_back(machine);
    self.work.notify_one();
    if state.ready.len() > state.idle {
      self.bell.ring(None);
    }
  }

  pub fn send(&self, mail: &Mail<'a>, message: Message) {
    self.send_in(&mut lock(&self.state), mail, message);
  }

  fn send_in(&self, state: &mut State<'a>, mail: &Mail<'a>, message: Message) {
    match mail.put(message) {
      Some(machine) => self.wake(state, machine),
      None => Self::wake_main(state, mail.id),
    }
  }

  /// Someone gets what it waited for in a cell, or the next one if its machine
  /// has ended.
  pub fn give(&self, cell: &Arc<Cell>, notice: Option<Notice>) {
    let mut next = notice;
    while let Some((waiter, gift)) = next {
      let mut state = lock(&self.state);
      if let Some(mail) = state.mails.get(&waiter.machine).cloned() {
        let message = Message::Given { ticket: waiter.ticket, cell: Arc::clone(cell), gift };
        return self.send_in(&mut state, &mail, message);
      }
      drop(state);
      next = cell.give_back(gift);
    }
  }

  /// The program cannot end if nobody has anything to do and nothing can
  /// come from outside.
  fn notice_stuck(state: &mut State<'a>) {
    if state.active > 0 || state.hosted > 0 || !state.timers.is_empty() || state.stopped {
      return;
    }
    if let Some(mail) = state.resting.and_then(|id| state.mails.get(&id).cloned()) {
      state.stuck = true;
      let _ = mail.poke();
      Self::wake_main(state, mail.id);
    }
  }

  pub fn take_stuck(&self) -> bool {
    std::mem::take(&mut lock(&self.state).stuck)
  }

  /// Where the tasks of the other machines wait.
  pub fn places(&self) -> Vec<String> {
    let mails: Vec<Arc<Mail<'a>>> = lock(&self.state).mails.values().cloned().collect();
    mails.iter().filter_map(|mail| mail.look(|machine| machine.waiting_places())).flatten().collect()
  }

  /// Whether another machine waits for a thread.
  pub fn is_busy(&self) -> bool {
    !lock(&self.state).ready.is_empty()
  }

  /// A machine starts to wait.
  fn rest(&self, state: &mut State<'a>, id: u64, due: Option<u64>, host: bool) {
    state.active = state.active.saturating_sub(1);
    state.hosted += i64::from(host);
    // The other thread has to know if this is the next time, or if nobody
    // else makes the time of a test pass.
    let first = state.timers.peek().is_none_or(|Reverse((time, _))| due.is_some_and(|due| due < *time));
    if let Some(due) = due
      && state.alarms.get(&id).is_none_or(|alarm| due < *alarm)
    {
      state.alarms.insert(id, due);
      state.timers.push(Reverse((due, id)));
    }
    if first || (state.active == 0 && self.time.is_false()) {
      self.bell.ring(None);
    }
    Self::notice_stuck(state);
  }

  /// The main thread waits. It looks at other things after a while.
  pub fn wait(&self, mail: &Mail<'a>, due: Option<u64>, host: bool, longest: Duration) {
    let mut state = lock(&self.state);
    // Nobody can send a message while the state is locked.
    if mail.hear() {
      return;
    }
    state.resting = Some(mail.id);
    self.rest(&mut state, mail.id, due, host);
    drop(state);
    mail.wait(longest);
    let mut state = lock(&self.state);
    Self::wake_main(&mut state, mail.id);
    state.hosted -= i64::from(host);
  }

  /// The program ended, and so does everything else.
  pub fn stop(&self) {
    let mut state = lock(&self.state);
    state.stopped = true;
    let ready = std::mem::take(&mut state.ready);
    let mails = std::mem::take(&mut state.mails);
    drop(state);
    self.work.notify_all();
    self.bell.ring(None);
    drop(ready);
    for mail in mails.into_values() {
      drop(mail.empty());
    }
  }

  fn next(&self) -> Option<Box<Machine<'a>>> {
    let mut state = lock(&self.state);
    loop {
      if state.stopped {
        return None;
      }
      if let Some(machine) = state.ready.pop_front() {
        state.running.insert(machine.number(), Instant::now());
        return Some(machine);
      }
      state.idle += 1;
      state = self.work.wait(state).unwrap_or_else(PoisonError::into_inner);
      state.idle -= 1;
    }
  }

  fn work(&self) {
    let _ending = Failing(self);
    while let Some(mut machine) = self.next() {
      let id = machine.number();
      let turn = machine.take_turn();
      lock(&self.state).running.remove(&id);
      match turn {
        Turn::Again => self.enqueue(&mut lock(&self.state), machine),
        Turn::Waits { due, host } => self.park(machine, due, host),
        Turn::Ended => {
          let mail = lock(&self.state).mails.remove(&id);
          // What came too late for it goes to others.
          for message in mail.iter().flat_map(|mail| mail.take()) {
            if let Message::Given { cell, gift, .. } = message {
              self.give(&cell, cell.give_back(gift));
            }
          }
          let mut state = lock(&self.state);
          state.active = state.active.saturating_sub(1);
          // The time of a test may depend on this one.
          if state.active == 0 {
            self.bell.ring(None);
          }
          Self::notice_stuck(&mut state);
        }
      }
    }
  }

  fn park(&self, mut machine: Box<Machine<'a>>, due: Option<u64>, host: bool) {
    let Some(mail) = machine.mail() else { return };
    machine.hosted = host;
    match mail.park(machine) {
      Some(mut machine) => {
        // Nobody counted it.
        machine.hosted = false;
        self.enqueue(&mut lock(&self.state), machine);
      }
      None => {
        self.rest(&mut lock(&self.state), mail.id, due, host);
        // The program could have ended just before.
        if self.is_stopped() {
          drop(mail.empty());
        }
      }
    }
  }

  /// A machine that waited for the host does not now.
  pub fn leave_host(&self) {
    lock(&self.state).hosted -= 1;
  }

  /// Wakes the machines whose time has come, shares the threads and starts new
  /// ones. Each test with parallel tasks has its own threads.
  pub fn watch<'scope>(&'scope self, scope: &'scope Scope<'scope, '_>) {
    let mut wait = LONG;
    let mut before = Instant::now();
    let mut rested = before;
    loop {
      let mut woken = self.bell.wait(wait);
      let now = Instant::now();
      let passed = now - before;
      before = now;
      let mut state = lock(&self.state);
      if state.stopped {
        return;
      }
      if state.active == 0 {
        rested = now;
      }
      wait = self.pass_time(&state, passed, now - rested);
      let time = self.time.now();
      while let Some(&Reverse((due, id))) = state.timers.peek()
        && due <= time
      {
        state.timers.pop();
        if state.alarms.get(&id) == Some(&due) {
          state.alarms.remove(&id);
        }
        woken.push(id);
      }
      if let Some(&Reverse((due, _))) = state.timers.peek()
        && !self.time.is_false()
      {
        wait = wait.min(Duration::from_micros(due - time));
      }
      if !state.ready.is_empty() {
        wait = wait.min(SLICE);
        self.share_threads(&mut state, now);
        if state.idle == 0 && state.workers < self.limit {
          state.workers += 1;
          scope.spawn(|| self.work());
        }
      }
      let mails: Vec<Arc<Mail<'a>>> = woken.iter().filter_map(|id| state.mails.get(id).cloned()).collect();
      for mail in mails {
        match mail.poke() {
          Some(machine) => self.wake(&mut state, machine),
          None => Self::wake_main(&mut state, mail.id),
        }
      }
      Self::notice_stuck(&mut state);
    }
  }

  /// The time of a test goes to the next moment that someone waits for. While
  /// the host works, or a task does it for long, it passes as the real one.
  fn pass_time(&self, state: &State<'a>, passed: Duration, busy: Duration) -> Duration {
    if !self.time.is_false() || state.timers.is_empty() {
      return LONG;
    }
    if state.active > 0 && busy < PATIENCE {
      return PATIENCE;
    }
    if state.active > 0 || state.hosted > 0 {
      let passed = u64::try_from(passed.min(TICK * 2).as_micros()).unwrap_or(0);
      self.time.reach(self.time.now().saturating_add(passed));
      return TICK;
    }
    if let Some(&Reverse((due, _))) = state.timers.peek() {
      self.time.reach(due);
    }
    LONG
  }

  fn share_threads(&self, state: &mut State<'a>, now: Instant) {
    for (id, since) in &state.running {
      if now - *since >= SLICE
        && let Some(mail) = state.mails.get(id)
      {
        mail.attention.store(true, std::sync::atomic::Ordering::Relaxed);
      }
    }
  }
}

/// A thread that fails ends the program, which would wait for it forever.
struct Failing<'r, 'a>(&'r Runtime<'a>);

impl Drop for Failing<'_, '_> {
  fn drop(&mut self) {
    if std::thread::panicking() {
      self.0.stop();
    }
  }
}

/// Ends the other threads, also if the main one fails.
pub(crate) struct Ending<'r, 'a>(pub &'r Runtime<'a>);

impl Drop for Ending<'_, '_> {
  fn drop(&mut self) {
    self.0.stop();
  }
}
