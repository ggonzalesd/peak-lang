//! The thread that waits for every socket, and for the time of what waits.

use std::collections::{BTreeMap, HashMap};
use std::io::ErrorKind;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use mio::event::Source;
use mio::{Events, Interest, Poll, Registry, Token, Waker};

use crate::{Listener, Problem, Socket, Stream, lock};

const EVENTS: usize = 1024;
/// After an error that the system should never give.
const PAUSE: Duration = Duration::from_millis(10);

/// What a socket does when the system, or the time, says so.
pub(crate) trait Waits: Send + Sync {
  /// The socket can go on, maybe.
  fn ready(self: Arc<Self>, token: u64);
  /// The time of an operation ended.
  fn expired(self: Arc<Self>, id: u64);
}

pub struct Reactor {
  registry: Registry,
  waker: Waker,
  waiting: Mutex<HashMap<u64, Arc<dyn Waits>>>,
  /// What programs use by its number.
  open: Mutex<HashMap<u64, Socket>>,
  times: Mutex<BTreeMap<(Instant, u64), Arc<dyn Waits>>>,
  last: AtomicU64,
}

/// For the token of the waker.
const WAKE: u64 = 0;

impl Reactor {
  /// The one of the process, which starts with its first use.
  pub fn get() -> Result<&'static Self, Problem> {
    static REACTOR: OnceLock<Result<Reactor, Problem>> = OnceLock::new();
    static THREAD: OnceLock<Result<(), Problem>> = OnceLock::new();
    let mut poll = None;
    let reactor = REACTOR
      .get_or_init(|| {
        let created = Poll::new()?;
        let registry = created.registry().try_clone()?;
        let waker = Waker::new(created.registry(), token(WAKE))?;
        poll = Some(created);
        Ok(Self {
          registry,
          waker,
          waiting: Mutex::default(),
          open: Mutex::default(),
          times: Mutex::default(),
          last: AtomicU64::new(WAKE),
        })
      })
      .as_ref()
      .map_err(Clone::clone)?;
    // Only the one that created it has the poll.
    if let Some(poll) = poll {
      let run = move || reactor.run(poll);
      let thread = std::thread::Builder::new().name("network".into()).spawn(run);
      let _ = THREAD.set(thread.map(drop).map_err(Problem::from));
    }
    match THREAD.get() {
      Some(Err(problem)) => Err(problem.clone()),
      _ => Ok(reactor),
    }
  }

  fn run(&self, mut poll: Poll) {
    let mut events = Events::with_capacity(EVENTS);
    loop {
      let next = lock(&self.times).keys().next().map(|&(due, _)| due);
      let wait = next.map(|due| due.saturating_duration_since(Instant::now()));
      if let Err(error) = poll.poll(&mut events, wait) {
        if error.kind() != ErrorKind::Interrupted {
          std::thread::sleep(PAUSE);
        }
        continue;
      }
      for event in &events {
        let number = event.token().0 as u64;
        let found = lock(&self.waiting).get(&number).cloned();
        if let Some(found) = found {
          found.ready(number);
        }
      }
      self.expire();
    }
  }

  fn expire(&self) {
    let now = Instant::now();
    loop {
      let mut times = lock(&self.times);
      let Some(entry) = times.first_entry().filter(|entry| entry.key().0 <= now) else { return };
      let ((_, id), waits) = entry.remove_entry();
      drop(times);
      waits.expired(id);
    }
  }

  pub(crate) fn next_number(&self) -> u64 {
    self.last.fetch_add(1, Ordering::Relaxed) + 1
  }

  /// From now on the system says when the socket can go on.
  pub(crate) fn watch(
    &self,
    socket: &mut impl Source,
    number: u64,
    interest: Interest,
    waits: Arc<dyn Waits>,
  ) -> Result<(), Problem> {
    lock(&self.waiting).insert(number, waits);
    let registered = self.registry.register(socket, token(number), interest);
    if registered.is_err() {
      lock(&self.waiting).remove(&number);
    }
    Ok(registered?)
  }

  /// A socket that already had this number has another owner.
  pub(crate) fn hand_over(&self, number: u64, waits: Arc<dyn Waits>) {
    lock(&self.waiting).insert(number, waits);
  }

  pub(crate) fn unwatch(&self, socket: &mut impl Source, number: u64) {
    lock(&self.waiting).remove(&number);
    let _ = self.registry.deregister(socket);
  }

  pub(crate) fn add_time(&self, due: Instant, id: u64, waits: Arc<dyn Waits>) {
    let mut times = lock(&self.times);
    let first = times.keys().next().is_none_or(|&(next, _)| due < next);
    times.insert((due, id), waits);
    drop(times);
    if first {
      let _ = self.waker.wake();
    }
  }

  pub(crate) fn forget_time(&self, due: Instant, id: u64) {
    lock(&self.times).remove(&(due, id));
  }

  /// Programs use it by its number until `close`.
  pub fn open(&self, number: u64, socket: Socket) {
    lock(&self.open).insert(number, socket);
  }

  pub fn stream(&self, number: u64) -> Result<Arc<Stream>, Problem> {
    match lock(&self.open).get(&number) {
      Some(Socket::Stream(stream)) => Ok(Arc::clone(stream)),
      _ => Err(Problem::closed()),
    }
  }

  /// `None` if it is closed.
  pub fn listener(&self, number: u64) -> Option<Arc<Listener>> {
    match lock(&self.open).get(&number) {
      Some(Socket::Listener(listener)) => Some(Arc::clone(listener)),
      _ => None,
    }
  }

  /// Closing twice is not an error.
  pub fn close(&self, number: u64) {
    let found = lock(&self.open).remove(&number);
    match found {
      Some(Socket::Stream(stream)) => stream.close(),
      Some(Socket::Listener(listener)) => listener.close(),
      None => {}
    }
  }
}

fn token(number: u64) -> Token {
  Token(number as usize)
}
