//! A thread that sets the flag, for systems without the signal.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::Duration;

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// The time limit. A blocking read is not interrupted.
#[derive(Default)]
pub struct Alarm {
  /// Dropping it ends the watcher.
  cancel: Option<(Sender<()>, thread::JoinHandle<()>)>,
}

impl Alarm {
  pub fn install() -> io::Result<Self> {
    Ok(Self::default())
  }

  /// Clears the flag and starts the limit. Zero is no limit.
  pub fn start(&mut self, milliseconds: u32) {
    self.stop();
    INTERRUPTED.store(false, Ordering::Relaxed);
    if milliseconds == 0 {
      return;
    }
    let (sender, receiver) = channel();
    let watcher = thread::spawn(move || {
      let limit = Duration::from_millis(milliseconds.into());
      if receiver.recv_timeout(limit) == Err(RecvTimeoutError::Timeout) {
        INTERRUPTED.store(true, Ordering::Relaxed);
      }
    });
    self.cancel = Some((sender, watcher));
  }

  /// Stops the limit. The flag keeps its value.
  pub fn stop(&mut self) {
    if let Some((sender, watcher)) = self.cancel.take() {
      drop(sender);
      // It only fails if the watcher panicked, which it cannot.
      let _ = watcher.join();
    }
  }

  pub fn flag(&self) -> &'static AtomicBool {
    &INTERRUPTED
  }
}

impl Drop for Alarm {
  fn drop(&mut self) {
    self.stop();
  }
}
