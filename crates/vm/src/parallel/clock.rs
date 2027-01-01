//! The time that the threads of a program share.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

pub(crate) struct Time {
  start: Instant,
  /// The time of a test, which passes when no thread has anything to do.
  jumps: Option<AtomicU64>,
}

impl Time {
  pub fn new(is_test: bool) -> Self {
    Self { start: Instant::now(), jumps: is_test.then(AtomicU64::default) }
  }

  pub fn is_false(&self) -> bool {
    self.jumps.is_some()
  }

  /// Microseconds since the start.
  pub fn now(&self) -> u64 {
    match &self.jumps {
      Some(now) => now.load(Ordering::Acquire),
      None => u64::try_from(self.start.elapsed().as_micros()).unwrap_or(u64::MAX),
    }
  }

  /// Only the time of a test can go to another moment.
  pub fn reach(&self, time: u64) {
    if let Some(now) = &self.jumps {
      now.fetch_max(time, Ordering::AcqRel);
    }
  }
}
