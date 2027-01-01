//! Files that stay open.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Write};
use std::sync::{Mutex, PoisonError};

use crate::{Failure, Job, Outcome, Reply, Worked, text};

type Step = Box<dyn FnOnce(&mut File) + Send>;

pub struct OpenFile {
  file: Mutex<File>,
  /// In the order in which the program asked for them.
  steps: Mutex<VecDeque<Step>>,
}

impl OpenFile {
  pub fn new(file: File) -> Self {
    Self { file: Mutex::new(file), steps: Mutex::default() }
  }

  pub fn add(&self, step: Step) {
    self.steps.lock().unwrap_or_else(PoisonError::into_inner).push_back(step);
  }

  /// The file goes first, so that two threads keep the order of the steps.
  pub fn run_next(&self) {
    let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
    let step = self.steps.lock().unwrap_or_else(PoisonError::into_inner).pop_front();
    if let Some(step) = step {
      step(&mut file);
    }
  }
}

pub fn work(file: &mut File, job: &Job) -> Worked {
  let reply = match &*job.operation {
    "file.read" => {
      let limit = u64::try_from(job.number(1)).unwrap_or(0);
      let mut bytes = Vec::new();
      file.take(limit).read_to_end(&mut bytes)?;
      Reply { numbers: vec![0], texts: Vec::new(), bytes }
    }
    "file.read_text" => {
      let mut bytes = Vec::new();
      file.read_to_end(&mut bytes)?;
      Reply::text(text(bytes)?)
    }
    "file.write" => {
      file.write_all(contents(job, 0))?;
      Reply::numbers(&[])
    }
    other => return Err(Failure::other(format!("Unknown operation '{other}'"))),
  };
  Ok(Outcome::Reply(reply))
}

/// What to write: the text at this position, or the bytes if there is none.
pub fn contents(job: &Job, index: usize) -> &[u8] {
  job.texts.get(index).map_or(&job.bytes, |text| text.as_bytes())
}
