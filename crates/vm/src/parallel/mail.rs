//! What the machines tell each other. One that has nothing to do waits inside
//! its own mail, so a message cannot get lost between both.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use super::cell::{Cell, Gift};
use super::lock;
use super::parcel::Parcel;
use crate::machine::Machine;

/// How a parallel task ended.
pub(crate) enum Outcome {
  Result(Parcel),
  /// The message of what stopped it.
  Stopped(Vec<u8>),
  Cancelled,
}

pub(crate) enum Message {
  /// A parallel task that this machine started has ended.
  Done { job: u64, outcome: Outcome },
  /// Text printed inside an `assert.prints` of this machine.
  Output(Vec<u8>),
  /// What a task asked of a shared cell.
  Given { ticket: u64, cell: Arc<Cell>, gift: Gift },
  /// Close what is open and leave.
  Cancel,
  /// Nobody waits for this machine.
  End,
}

#[derive(Default)]
struct Inbox<'a> {
  messages: Vec<Message>,
  /// The machine, while it waits.
  parked: Option<Box<Machine<'a>>>,
  /// The time or the host has something for it.
  poked: bool,
}

pub(crate) struct Mail<'a> {
  pub id: u64,
  /// The machine has to look at its messages in its next turn of a loop.
  pub attention: AtomicBool,
  inbox: Mutex<Inbox<'a>>,
  /// The main thread waits here.
  bell: Condvar,
}

impl<'a> Mail<'a> {
  pub fn new(id: u64) -> Arc<Self> {
    Arc::new(Self {
      id,
      attention: AtomicBool::new(false),
      inbox: Mutex::new(Inbox::default()),
      bell: Condvar::new(),
    })
  }

  /// Returns the machine if it was waiting, to run it again.
  #[must_use]
  pub fn put(&self, message: Message) -> Option<Box<Machine<'a>>> {
    let mut inbox = lock(&self.inbox);
    let urgent = matches!(message, Message::Cancel | Message::End);
    inbox.messages.push(message);
    let parked = inbox.parked.take();
    if urgent && parked.is_none() {
      self.attention.store(true, Ordering::Relaxed);
    }
    self.bell.notify_one();
    parked
  }

  #[must_use]
  pub fn poke(&self) -> Option<Box<Machine<'a>>> {
    let mut inbox = lock(&self.inbox);
    let parked = inbox.parked.take();
    inbox.poked = parked.is_none();
    self.bell.notify_one();
    parked
  }

  pub fn take(&self) -> Vec<Message> {
    std::mem::take(&mut lock(&self.inbox).messages)
  }

  /// Whether the machine has something to look at before it waits. It hears
  /// each poke once.
  pub fn hear(&self) -> bool {
    let mut inbox = lock(&self.inbox);
    std::mem::take(&mut inbox.poked) || !inbox.messages.is_empty()
  }

  /// Leaves the machine waiting, or returns it if there is something for it.
  pub fn park(&self, machine: Box<Machine<'a>>) -> Option<Box<Machine<'a>>> {
    let mut inbox = lock(&self.inbox);
    if std::mem::take(&mut inbox.poked) || !inbox.messages.is_empty() {
      return Some(machine);
    }
    inbox.parked = Some(machine);
    None
  }

  /// Looks at the machine if it waits.
  pub fn look<T>(&self, action: impl FnOnce(&mut Machine<'a>) -> T) -> Option<T> {
    lock(&self.inbox).parked.as_deref_mut().map(action)
  }

  /// Takes the machine because the program ends.
  pub fn empty(&self) -> Option<Box<Machine<'a>>> {
    self.attention.store(true, Ordering::Relaxed);
    lock(&self.inbox).parked.take()
  }

  /// The main thread waits for something, at most this time.
  pub fn wait(&self, time: Duration) {
    let mut inbox = lock(&self.inbox);
    if inbox.messages.is_empty() && !inbox.poked {
      inbox = self.bell.wait_timeout(inbox, time).unwrap_or_else(PoisonError::into_inner).0;
    }
    inbox.poked = false;
  }
}
