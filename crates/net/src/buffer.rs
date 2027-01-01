//! What arrived and nobody has read.

use crate::{Kind, Problem, Want};

/// What is used at the start stays until it is this large.
const KEPT: usize = 64 * 1024;

#[derive(Default)]
pub(crate) struct Buffer {
  bytes: Vec<u8>,
  /// Where what is left starts.
  start: usize,
  /// How many of the rest have no line break.
  searched: usize,
}

impl Buffer {
  fn rest(&self) -> &[u8] {
    self.bytes.get(self.start..).unwrap_or_default()
  }

  pub fn len(&self) -> usize {
    self.rest().len()
  }

  pub fn is_empty(&self) -> bool {
    self.rest().is_empty()
  }

  pub fn add(&mut self, bytes: &[u8]) {
    self.bytes.extend_from_slice(bytes);
  }

  /// Puts back what someone took and did not use.
  pub fn give_back(&mut self, bytes: Vec<u8>) {
    self.searched = 0;
    self.bytes.splice(..self.start, bytes);
    self.start = 0;
  }

  fn take(&mut self, count: usize) -> Vec<u8> {
    self.searched = 0;
    let taken = self.rest().get(..count).unwrap_or_default().to_vec();
    self.start += taken.len();
    if self.start == self.bytes.len() {
      self.bytes.clear();
      self.start = 0;
      self.bytes.shrink_to(KEPT);
    } else if self.start > KEPT {
      self.bytes.drain(..self.start);
      self.start = 0;
    }
    taken
  }

  /// What a read gives, or `None` if it needs more. After the end nothing else
  /// arrives.
  pub fn answer(&mut self, want: Want, ended: bool) -> Option<Result<Vec<u8>, Problem>> {
    let count = self.rest().len();
    let too_long =
      |limit: usize| Some(Err(Problem::new(Kind::TooLong, format!("it is longer than {limit} bytes"))));
    match want {
      Want::Some(limit) if count > 0 || ended || limit == 0 => Some(Ok(self.take(count.min(limit)))),
      Want::Exact(wanted) if count >= wanted => Some(Ok(self.take(wanted))),
      Want::Exact(wanted) if ended => {
        let message = format!("the connection ended after {count} of {wanted} bytes");
        Some(Err(Problem::new(Kind::Closed, message)))
      }
      Want::Line(limit) => {
        let rest = self.rest();
        let found = rest.iter().skip(self.searched).position(|&byte| byte == b'\n');
        let end = found.map(|position| self.searched + position + 1).or(ended.then_some(count));
        match end {
          Some(end) if end > limit => too_long(limit),
          Some(end) => Some(Ok(self.take(end))),
          None if count >= limit => too_long(limit),
          None => {
            self.searched = count;
            None
          }
        }
      }
      Want::Frame { end, limit, .. } => match end(self.rest()) {
        Some(end) if end > limit => too_long(limit),
        Some(end) => Some(Ok(self.take(end))),
        None if count >= limit => too_long(limit),
        None if ended && count > 0 => {
          Some(Err(Problem::new(Kind::Closed, "the connection ended in the middle of a message")))
        }
        None => ended.then(|| Ok(Vec::new())),
      },
      Want::Rest(limit) if count > limit => too_long(limit),
      Want::Rest(_) if ended => Some(Ok(self.take(count))),
      _ => None,
    }
  }
}
