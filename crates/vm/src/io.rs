//! The streams of a program.

use std::io::{BufRead, Write};
use std::time::Duration;

/// A line of the input, or why there is none.
#[derive(Debug, PartialEq, Eq)]
pub enum Line {
  /// Without its line break.
  Text(Vec<u8>),
  /// The end of the input.
  End,
  /// It has a zero byte or it is too long.
  Invalid,
  /// The stream failed.
  Failed,
  OutOfMemory,
}

pub trait Io: Send {
  /// Reads a line of at most `limit` bytes.
  fn read_line(&mut self, limit: usize) -> Line;
  /// Starts to read a line, if it has not started yet, and waits at most this
  /// time for it. None if there is no line yet.
  fn poll_line(&mut self, limit: usize, _wait: Duration) -> Option<Line> {
    Some(self.read_line(limit))
  }
  /// Writes all the bytes to the standard output and flushes it.
  fn write_out(&mut self, bytes: &[u8]) -> std::io::Result<()>;
  /// The same with the standard error.
  fn write_err(&mut self, bytes: &[u8]) -> std::io::Result<()>;
}

impl<T: Io + ?Sized> Io for &mut T {
  fn read_line(&mut self, limit: usize) -> Line {
    (**self).read_line(limit)
  }

  fn poll_line(&mut self, limit: usize, wait: Duration) -> Option<Line> {
    (**self).poll_line(limit, wait)
  }

  fn write_out(&mut self, bytes: &[u8]) -> std::io::Result<()> {
    (**self).write_out(bytes)
  }

  fn write_err(&mut self, bytes: &[u8]) -> std::io::Result<()> {
    (**self).write_err(bytes)
  }
}

/// Reads a line byte by byte from a buffer: what
/// follows an invalid byte stays for the next line.
pub fn read_line_from(input: &mut impl BufRead, limit: usize) -> Line {
  let mut line = Vec::new();
  let newline = loop {
    let buffer = match input.fill_buf() {
      Ok(buffer) => buffer,
      Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
      Err(_) => return Line::Failed,
    };
    if buffer.is_empty() {
      break false;
    }
    let room = limit - line.len();
    let stop = buffer.iter().take(room).position(|&byte| byte == b'\n' || byte == 0);
    let count = stop.unwrap_or(buffer.len().min(room));
    if line.try_reserve(count).is_err() {
      return Line::OutOfMemory;
    }
    line.extend_from_slice(buffer.get(..count).unwrap_or_default());
    let next = buffer.get(count).copied();
    match next {
      Some(b'\n') => {
        input.consume(count + 1);
        break true;
      }
      // A zero, or a byte after the last one that fits.
      Some(byte) if byte == 0 || line.len() == limit => {
        input.consume(count + 1);
        return Line::Invalid;
      }
      _ => input.consume(count),
    }
  };
  if !newline && line.is_empty() {
    return Line::End;
  }
  if newline && line.last() == Some(&b'\r') {
    line.pop();
  }
  Line::Text(line)
}

/// The standard streams of the process.
#[derive(Debug, Default)]
pub struct StdIo {
  /// The C stops reading after the first end of the input.
  ended: bool,
}

impl StdIo {
  pub fn new() -> Self {
    Self::default()
  }
}

impl Io for StdIo {
  fn read_line(&mut self, limit: usize) -> Line {
    if self.ended {
      return Line::End;
    }
    let mut input = Ending { input: std::io::stdin().lock(), ended: false };
    let line = read_line_from(&mut input, limit);
    self.ended = input.ended;
    line
  }

  fn write_out(&mut self, bytes: &[u8]) -> std::io::Result<()> {
    let mut output = std::io::stdout().lock();
    output.write_all(bytes)?;
    output.flush()
  }

  fn write_err(&mut self, bytes: &[u8]) -> std::io::Result<()> {
    std::io::stderr().lock().write_all(bytes)
  }
}

/// Remembers that the input ended.
struct Ending<R> {
  input: R,
  ended: bool,
}

impl<R: BufRead> std::io::Read for Ending<R> {
  fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
    self.input.read(buffer)
  }
}

impl<R: BufRead> BufRead for Ending<R> {
  fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
    let buffer = self.input.fill_buf()?;
    self.ended |= buffer.is_empty();
    Ok(buffer)
  }

  fn consume(&mut self, amount: usize) {
    self.input.consume(amount);
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn lines(input: &[u8], limit: usize) -> Vec<Line> {
    // A small buffer splits the lines.
    let mut input = std::io::BufReader::with_capacity(2, input);
    let mut lines = Vec::new();
    loop {
      match read_line_from(&mut input, limit) {
        Line::End => return lines,
        line => lines.push(line),
      }
    }
  }

  #[test]
  fn lines_and_invalid_bytes() {
    let text = |bytes: &[u8]| Line::Text(bytes.to_vec());
    assert_eq!(lines(b"a\r\n\n\r\nbc\r", 9), [text(b"a"), text(b""), text(b""), text(b"bc\r")]);
    assert_eq!(lines(b"ab\0cd\n", 9), [Line::Invalid, text(b"cd")]);
    assert_eq!(lines(b"abc\nabcdef\n", 3), [text(b"abc"), Line::Invalid, text(b"ef")]);
    assert_eq!(lines(b"abc", 3), [text(b"abc")]);
  }
}
