//! The standard streams of a program, where a time limit ends a read and a
//! thread reads if other tasks can go on.

use std::io::{self, BufRead, ErrorKind, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

use peak_vm::{Io, Line, StdIo, read_line_from};

pub struct Console<'f> {
  output: StdIo,
  interrupted: &'f AtomicBool,
  /// Nothing is read after the first end of the input.
  ended: bool,
  /// The line that a thread reads now, and if the input ended with it.
  pending: Option<Receiver<(Line, bool)>>,
}

/// How often a wait looks at `interrupted`.
const NAP: Duration = Duration::from_millis(50);

impl<'f> Console<'f> {
  /// A read fails once `interrupted` is set and a signal arrives.
  pub fn new(interrupted: &'f AtomicBool) -> Self {
    Self { output: StdIo::new(), interrupted, ended: false, pending: None }
  }

  /// Tries the input again, after a limit that may have left it as ended.
  pub fn reopen(&mut self) {
    self.ended = false;
  }
}

impl Console<'_> {
  fn receive(&mut self, wait: Duration) -> Option<Line> {
    let (line, ended) = match self.pending.as_ref()?.recv_timeout(wait) {
      Ok(read) => read,
      Err(RecvTimeoutError::Timeout) => return None,
      Err(RecvTimeoutError::Disconnected) => (Line::Failed, false),
    };
    self.pending = None;
    self.ended = ended;
    Some(line)
  }
}

/// Reads a line, and tells if the input ended.
fn read(interrupted: &AtomicBool, limit: usize) -> (Line, bool) {
  let mut input = Limited { input: io::stdin().lock(), interrupted, ended: false };
  let line = read_line_from(&mut input, limit);
  (line, input.ended)
}

impl Io for Console<'_> {
  fn read_line(&mut self, limit: usize) -> Line {
    if self.ended {
      return Line::End;
    }
    // The line that a thread started to read goes first.
    while self.pending.is_some() {
      if let Some(line) = self.receive(NAP) {
        return line;
      }
      if self.interrupted.load(Ordering::Relaxed) {
        return Line::Failed;
      }
    }
    let (line, ended) = read(self.interrupted, limit);
    self.ended = ended;
    line
  }

  fn poll_line(&mut self, limit: usize, wait: Duration) -> Option<Line> {
    if self.ended {
      return Some(Line::End);
    }
    if self.pending.is_none() {
      let (sender, receiver) = channel();
      let reader = move || {
        // Nobody receives the line if the program ends before it.
        let _ = sender.send(read(&AtomicBool::new(false), limit));
      };
      if std::thread::Builder::new().spawn(reader).is_err() {
        return Some(self.read_line(limit));
      }
      self.pending = Some(receiver);
    }
    self.receive(wait)
  }

  fn write_out(&mut self, bytes: &[u8]) -> io::Result<()> {
    self.output.write_out(bytes)
  }

  fn write_err(&mut self, bytes: &[u8]) -> io::Result<()> {
    self.output.write_err(bytes)
  }
}

/// `read_line_from` tries again after an interrupted read, so after the limit
/// the error must be another one.
struct Limited<'f, R> {
  input: R,
  interrupted: &'f AtomicBool,
  ended: bool,
}

impl<R: BufRead> Read for Limited<'_, R> {
  fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
    self.input.read(buffer)
  }
}

impl<R: BufRead> BufRead for Limited<'_, R> {
  fn fill_buf(&mut self) -> io::Result<&[u8]> {
    let late = || io::Error::other("Interrupted by the time limit");
    if self.interrupted.load(Ordering::Relaxed) {
      return Err(late());
    }
    match self.input.fill_buf() {
      Ok(buffer) => {
        self.ended |= buffer.is_empty();
        Ok(buffer)
      }
      Err(error) if error.kind() == ErrorKind::Interrupted && self.interrupted.load(Ordering::Relaxed) => {
        Err(late())
      }
      Err(error) => Err(error),
    }
  }

  fn consume(&mut self, amount: usize) {
    self.input.consume(amount);
  }
}
