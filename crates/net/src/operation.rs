//! What a task waits for in a socket.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::reactor::Reactor;
use crate::stream::Stream;
use crate::{Listener, Problem, lock};

/// How much a read wants.
#[derive(Clone, Copy, Debug)]
pub enum Want {
  /// What there is, at most this many bytes. None at the end.
  Some(usize),
  /// Exactly this many.
  Exact(usize),
  /// Until a line break, which it includes, or the end. At most this many.
  Line(usize),
  /// Until the end, at most this many.
  Rest(usize),
  /// A message whose end `end` finds. Nothing if the connection ends before it
  /// starts. Once it starts, it has the time of `then`.
  Frame { end: fn(&[u8]) -> Option<usize>, limit: usize, then: Option<Duration> },
}

pub enum Answer {
  Bytes(Vec<u8>),
  Written,
  /// From `accept`, which gives none after the close, or from a connection.
  Stream(Option<Arc<Stream>>),
  Listener(Arc<Listener>),
}

pub type Ring = Box<dyn FnOnce() + Send>;

/// Where the answer waits for whoever asked.
#[derive(Default)]
pub struct Slot(Mutex<Option<Result<Answer, Problem>>>);

impl Slot {
  pub fn take(&self) -> Option<Result<Answer, Problem>> {
    lock(&self.0).take()
  }
}

pub struct Operation {
  pub(crate) id: u64,
  pub(crate) slot: Arc<Slot>,
  /// When it stops waiting.
  pub(crate) due: Option<Instant>,
  ring: Ring,
}

impl Operation {
  /// It rings once its answer is in the slot.
  pub fn new(reactor: &Reactor, due: Option<Instant>, ring: Ring) -> Self {
    Self { id: reactor.next_number(), slot: Arc::default(), due, ring }
  }

  pub fn id(&self) -> u64 {
    self.id
  }

  pub fn slot(&self) -> Arc<Slot> {
    Arc::clone(&self.slot)
  }

  pub(crate) fn finish(self, reactor: &Reactor, answer: Result<Answer, Problem>) {
    if let Some(due) = self.due {
      reactor.forget_time(due, self.id);
    }
    *lock(&self.slot.0) = Some(answer);
    (self.ring)();
  }

  /// The answer of something that no socket waits for.
  pub fn answer(self, reactor: &Reactor, answer: Result<Answer, Problem>) {
    self.finish(reactor, answer);
  }

  /// Nobody waits for it now.
  pub(crate) fn discard(self, reactor: &Reactor) {
    if let Some(due) = self.due {
      reactor.forget_time(due, self.id);
    }
  }
}
