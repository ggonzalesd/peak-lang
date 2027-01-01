//! The signals that a program waits for.
//!
//! The handler of a signal only writes it down. While someone waits for signals,
//! a thread looks at them and gives each one to every program that wants it.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use peak_sys::signal::{taken, unwatch, watch};

/// How often the thread looks at them.
const LOOK: Duration = Duration::from_millis(20);

/// Receives the signal, or nothing if its `Watch` closes.
type Waits = Box<dyn FnOnce(Option<usize>) + Send>;

/// The signals that someone opened with `process.signals`.
#[derive(Default)]
struct Watch {
  kinds: HashSet<usize>,
  came: VecDeque<usize>,
  /// By the number of their jobs.
  waiting: VecDeque<(i64, Waits)>,
}

impl Watch {
  fn arrive(&mut self, kind: usize) {
    match self.waiting.pop_front() {
      Some((_, waits)) => waits(Some(kind)),
      None => self.came.push_back(kind),
    }
  }
}

#[derive(Default)]
struct Watches {
  last: u64,
  open: BTreeMap<u64, Watch>,
  /// The thread is running.
  looks: bool,
}

static WATCHES: Mutex<Watches> = Mutex::new(Watches { last: 0, open: BTreeMap::new(), looks: false });

fn watches() -> MutexGuard<'static, Watches> {
  WATCHES.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Watches {
  fn wants(&self, kind: usize) -> bool {
    self.open.values().any(|watch| watch.kinds.contains(&kind))
  }

  /// Gives the signals that came.
  fn look(&mut self) {
    while let Some(kind) = taken() {
      for watch in self.open.values_mut().filter(|watch| watch.kinds.contains(&kind)) {
        watch.arrive(kind);
      }
    }
  }

  fn close(&mut self, number: u64) {
    let Some(closed) = self.open.remove(&number) else { return };
    for kind in closed.kinds {
      if !self.wants(kind) {
        unwatch(kind);
      }
    }
    for (_, waits) in closed.waiting {
      waits(None);
    }
  }
}

fn look_always() {
  loop {
    std::thread::sleep(LOOK);
    let mut watches = watches();
    if watches.open.is_empty() {
      watches.looks = false;
      return;
    }
    watches.look();
  }
}

/// The signals of a program.
#[derive(Default)]
pub struct Signals {
  open: HashSet<u64>,
  /// The watch that each job waits for.
  jobs: HashMap<i64, u64>,
}

impl Signals {
  pub fn open(&mut self, kinds: &[i64]) -> std::io::Result<u64> {
    let kinds: HashSet<usize> = kinds.iter().filter_map(|&kind| usize::try_from(kind).ok()).collect();
    let mut watches = watches();
    if !watches.looks {
      std::thread::Builder::new().name("signals".to_owned()).spawn(look_always)?;
      watches.looks = true;
    }
    // The ones from before are not for this.
    watches.look();
    for &kind in &kinds {
      if !watches.wants(kind) {
        watch(kind);
      }
    }
    watches.last += 1;
    let number = watches.last;
    watches.open.insert(number, Watch { kinds, ..Watch::default() });
    self.open.insert(number);
    Ok(number)
  }

  /// Calls `waits` now if a signal already came.
  pub fn next(&mut self, job: i64, number: u64, waits: Waits) {
    let mut watches = watches();
    watches.look();
    let Some(watch) = watches.open.get_mut(&number) else { return waits(None) };
    self.jobs.insert(job, number);
    match watch.came.pop_front() {
      Some(kind) => waits(Some(kind)),
      None => watch.waiting.push_back((job, waits)),
    }
  }

  /// The job has its reply.
  pub fn end(&mut self, job: i64) -> Option<u64> {
    self.jobs.remove(&job)
  }

  /// Nobody wants the reply of a job. Returns whether it will not come, or
  /// nothing if the job waits for something else.
  pub fn abandon(&mut self, job: i64) -> Option<bool> {
    let number = *self.jobs.get(&job)?;
    let mut watches = watches();
    let waiting = watches.open.get_mut(&number).map(|watch| {
      let before = watch.waiting.len();
      watch.waiting.retain(|(other, _)| *other != job);
      watch.waiting.len() < before
    });
    let left = waiting.unwrap_or(false);
    if left {
      self.jobs.remove(&job);
    }
    Some(left)
  }

  /// A signal that came for a job that nobody wants. The next one has it.
  pub fn give_back(number: u64, kind: usize) {
    if let Some(watch) = watches().open.get_mut(&number) {
      watch.came.push_front(kind);
    }
  }

  pub fn close(&mut self, number: u64) {
    if self.open.remove(&number) {
      watches().close(number);
    }
  }
}

impl Drop for Signals {
  fn drop(&mut self) {
    for number in std::mem::take(&mut self.open) {
      watches().close(number);
    }
  }
}
