//! Input, output and the texts that they print.

use std::borrow::Cow;

use peak_bytecode::program::FAILURE_TAG;

use crate::io::Line;
use crate::machine::{Machine, Run, fail, out_of_memory};
use crate::value::Value;

/// Bytes of a line of input.
pub(crate) const LINE_LIMIT: usize = 1 << 26;

impl Machine<'_> {
  /// What a printable value shows.
  fn printed(&self, value: &Value) -> Cow<'_, [u8]> {
    match self.bytes_of(value) {
      Some(bytes) => Cow::Borrowed(bytes),
      None => Cow::Owned(value.bits.to_string().into_bytes()),
    }
  }

  pub(crate) fn concatenate(&mut self, count: usize) -> Run {
    // The parts stay on the stack while the allocation may collect.
    let from = self.top_start(count)?;
    let parts = self.task.stack.get(from..).unwrap_or_default();
    let length = parts.iter().try_fold(0usize, |length, part| length.checked_add(self.printed(part).len()));
    let mut text = Vec::new();
    text.try_reserve_exact(length.ok_or_else(out_of_memory)?).map_err(|_| out_of_memory())?;
    for part in parts {
      text.extend_from_slice(&self.printed(part));
    }
    let value = self.new_text(text)?;
    self.task.stack.truncate(from);
    self.push(value);
    Ok(())
  }

  fn input_error(&mut self, message: &str) -> Run<Value> {
    let mut error = self.new_text(message.into())?;
    error.tags = FAILURE_TAG.into();
    Ok(error)
  }

  /// What `stdin.read_line().await` gives.
  pub(crate) fn line_value(&mut self, line: Line) -> Run<Value> {
    match line {
      Line::Text(line) => self.new_text(line),
      // Ok(None)
      Line::End => Ok(Value { tags: u64::from(FAILURE_TAG) << 8, ..Value::default() }),
      Line::Invalid => self.input_error("Invalid input or line too long"),
      Line::Failed => self.input_error("Input error"),
      Line::OutOfMemory => Err(fail("Out of memory")),
    }
  }

  pub(crate) fn write(&mut self, error: bool) -> Run {
    let value = self.pop()?;
    let mut line = self.printed(&value).into_owned();
    line.try_reserve(1).map_err(|_| out_of_memory())?;
    line.push(b'\n');
    if !error && self.captures > 0 {
      self.output.try_reserve(line.len()).map_err(|_| out_of_memory())?;
      self.output.extend_from_slice(&line);
      self.push(Value::default());
      return Ok(());
    }
    if !error && self.forward(&line) {
      self.push(Value::default());
      return Ok(());
    }
    let written = if error { self.io.write_err(&line) } else { self.io.write_out(&line) };
    let result = match written {
      Ok(()) => Value::default(),
      // Err(IoError.Write(message))
      Err(_) => {
        let mut failure = self.new_text(b"Output error".to_vec())?;
        failure.tags = u64::from(FAILURE_TAG) | 1 << 8;
        failure
      }
    };
    self.push(result);
    Ok(())
  }
}
