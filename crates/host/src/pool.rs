//! Threads that stay ready, for the disk and for some libraries of C.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use crate::Failure;

/// As many as Node has.
const THREADS: usize = 4;

pub type Work = Box<dyn FnOnce() + Send>;

/// Its threads start with the first work.
pub struct Pool {
  threads: usize,
  sender: Option<Sender<Work>>,
}

impl Default for Pool {
  fn default() -> Self {
    Self { threads: THREADS, sender: None }
  }
}

impl Pool {
  /// Its works go in order.
  pub fn single() -> Self {
    Self { threads: 1, sender: None }
  }

  pub fn run(&mut self, work: Work) -> Result<(), Failure> {
    let sender = match &self.sender {
      Some(sender) => sender,
      None => self.sender.insert(start(self.threads)?),
    };
    sender.send(work).map_err(|_| Failure::other("No thread can do this work"))
  }
}

fn start(threads: usize) -> Result<Sender<Work>, Failure> {
  let (sender, receiver) = channel();
  let receiver = Arc::new(Mutex::new(receiver));
  for count in 0..threads {
    let receiver = Arc::clone(&receiver);
    let thread = std::thread::Builder::new().spawn(move || work(&receiver));
    // One is enough.
    if let Err(error) = thread
      && count == 0
    {
      return Err(error.into());
    }
  }
  Ok(sender)
}

fn work(receiver: &Mutex<Receiver<Work>>) {
  loop {
    let next = receiver.lock().unwrap_or_else(PoisonError::into_inner).recv();
    match next {
      Ok(work) => work(),
      Err(_) => return,
    }
  }
}
