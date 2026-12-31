//! The standard streams of a program, where a time limit ends a read.

use std::io::{self, BufRead, ErrorKind, Read};
use std::sync::atomic::{AtomicBool, Ordering};

use peak_vm::{Io, Line, StdIo, read_line_from};

pub struct Console<'f> {
  output: StdIo,
  interrupted: &'f AtomicBool,
  /// Nothing is read after the first end of the input, as in the C.
  ended: bool,
}

impl<'f> Console<'f> {
  /// A read fails once `interrupted` is set and a signal arrives.
  pub fn new(interrupted: &'f AtomicBool) -> Self {
    Self { output: StdIo::new(), interrupted, ended: false }
  }

  /// Tries the input again, after a limit that may have left it as ended.
  pub fn reopen(&mut self) {
    self.ended = false;
  }
}

impl Io for Console<'_> {
  fn read_line(&mut self, limit: usize) -> Line {
    if self.ended {
      return Line::End;
    }
    let input = io::stdin().lock();
    let mut input = Limited { input, interrupted: self.interrupted, ended: false };
    let line = read_line_from(&mut input, limit);
    self.ended = input.ended;
    line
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
