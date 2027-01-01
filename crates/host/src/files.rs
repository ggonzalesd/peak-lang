//! Files that stay open.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Write};
use std::sync::{Mutex, PoisonError};

use crate::lines::next_lines;
use crate::{Failure, Job, Outcome, Reply, Worked, text};

type Step = Box<dyn FnOnce(&mut Contents) + Send>;

pub struct Contents {
  file: File,
  /// What `file.lines` read after its last line.
  rest: Vec<u8>,
}

pub struct OpenFile {
  file: Mutex<Contents>,
  /// In the order in which the program asked for them.
  steps: Mutex<VecDeque<Step>>,
}

impl OpenFile {
  pub fn new(file: File) -> Self {
    Self { file: Mutex::new(Contents { file, rest: Vec::new() }), steps: Mutex::default() }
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

pub fn work(contents: &mut Contents, job: &Job) -> Worked {
  let Contents { file, rest } = contents;
  let reply = match &*job.operation {
    "file.read" => {
      let limit = u64::try_from(job.number(1)).unwrap_or(0);
      let first = rest.len().min(usize::try_from(limit).unwrap_or(usize::MAX));
      let mut bytes: Vec<u8> = rest.drain(..first).collect();
      file.take(limit.saturating_sub(first as u64)).read_to_end(&mut bytes)?;
      Reply { numbers: vec![0], texts: Vec::new(), bytes }
    }
    "file.read_text" => {
      let mut bytes = std::mem::take(rest);
      file.read_to_end(&mut bytes)?;
      Reply::text(text(bytes)?)
    }
    "file.lines" => Reply::texts(next_lines(file, rest)?),
    "file.write" => {
      file.write_all(written(job, 0))?;
      Reply::numbers(&[])
    }
    other => return Err(Failure::other(format!("Unknown operation '{other}'"))),
  };
  Ok(Outcome::Reply(reply))
}

/// What to write: the text at this position, or the bytes if there is none.
pub fn written(job: &Job, index: usize) -> &[u8] {
  job.texts.get(index).map_or(&job.bytes, |text| text.as_bytes())
}
