//! Blocks that catch errors or output, failed asserts and test events.

use peak_bytecode::program::TestEvent;

use crate::machine::{Cause, Expect, Failure, Handler, Machine, Run, internal, out_of_memory};

/// The C builds the message of a block in a buffer of this size.
const DETAIL_LIMIT: usize = 1024;
/// Bytes of the name of a case.
const TITLE_LIMIT: usize = 256;

fn assert_failed(message: &str, mut detail: Vec<u8>) -> Failure {
  detail.truncate(DETAIL_LIMIT - 1);
  Failure(Box::new(Cause::Assert { message: message.into(), detail }))
}

fn contains(text: &[u8], part: &[u8]) -> bool {
  super::text::find(text, part).is_some()
}

impl Machine<'_> {
  /// Forgets the blocks that a jump leaves. Their output is lost.
  pub(crate) fn drop_handlers(&mut self, count: usize) {
    while self.task.handlers.len() > count {
      if let Some(Handler::Capture(start)) = self.task.handlers.pop() {
        self.output.truncate(start);
        self.captures -= 1;
      }
    }
  }

  pub(crate) fn expect(&mut self, error: bool, level: u16, end: usize) -> Run {
    let task = &mut self.task;
    let at = task.pc - 1;
    task.handlers.push(Handler::Expect(Expect {
      at,
      end,
      error,
      frames: task.frames.len(),
      loops: task.loops.len(),
      stack: task.stack.len(),
      slots: task.slots.len(),
      fields: task.fields.len(),
      output: self.output.len(),
      held: self.link.as_ref().map_or(0, |link| link.claims.held()),
    }));
    self.enter(level)
  }

  /// The block finished, but it had to stop.
  pub(crate) fn end_expect(&mut self) -> Run {
    let Some(Handler::Expect(block)) = self.task.handlers.pop() else {
      return Err(internal("no block to end"));
    };
    let expected = self.text(&self.top()?)?;
    let detail = if expected.is_empty() { Vec::new() } else { [b"  expected: \"", expected, b"\""].concat() };
    let message = if block.error { "it returned a value instead of an error" } else { "it did not stop" };
    Err(assert_failed(message, detail))
  }

  /// Continues after the innermost block that expects this error. A failed
  /// assert, the end of the test and an interruption go through.
  pub(crate) fn recover(&mut self, failure: Failure) -> Run {
    let Cause::Message(message) = &*failure.0 else { return Err(failure) };
    if self.is_interrupted() {
      return Err(failure);
    }
    self.find_expect();
    let found = self.task.handlers.iter().rposition(|handler| matches!(handler, Handler::Expect(_)));
    let Some(index) = found else { return Err(failure) };
    self.drop_handlers(index + 1);
    let Some(Handler::Expect(block)) = self.task.handlers.pop() else { return Err(failure) };
    let task = &mut self.task;
    task.frames.truncate(block.frames);
    let frame = task.frames.last().copied().ok_or_else(|| internal("no frame"))?;
    task.base = frame.base;
    task.region = frame.region;
    task.loops.truncate(block.loops);
    task.stack.truncate(block.stack);
    task.slots.truncate(block.slots);
    task.fields.truncate(block.fields);
    self.output.truncate(block.output);
    self.drop_holds(block.held);
    let expected = self.text(&self.top()?)?;
    if !contains(message, expected) {
      let detail = [b"  expected: \"", expected, b"\"\n  actual:   \"", message, b"\""].concat();
      let message = if block.error { "it returned another error" } else { "it stopped with another error" };
      // The error is at the block.
      self.task.pc = block.at + 1;
      return Err(assert_failed(message, detail));
    }
    self.pop()?;
    self.task.pc = block.end;
    Ok(())
  }

  pub(crate) fn capture(&mut self, level: u16) -> Run {
    self.task.handlers.push(Handler::Capture(self.output.len()));
    self.captures += 1;
    self.enter(level)
  }

  /// Leaves on the stack the text that the block printed.
  pub(crate) fn end_capture(&mut self) -> Run {
    let Some(Handler::Capture(start)) = self.task.handlers.pop() else {
      return Err(internal("no output to end"));
    };
    let text = self.output.get(start..).unwrap_or_default();
    let mut copy = Vec::new();
    copy.try_reserve_exact(text.len()).map_err(|_| out_of_memory())?;
    copy.extend_from_slice(text);
    let value = self.new_text(copy)?;
    self.push(value);
    self.output.truncate(start);
    self.captures -= 1;
    Ok(())
  }

  pub(crate) fn assert_fail(&mut self) -> Run {
    let detail = self.pop()?;
    let message = self.pop()?;
    let detail = self.text(&detail)?.to_vec();
    let message = self.text(&message)?.to_vec();
    Err(Failure(Box::new(Cause::Assert { message, detail })))
  }

  pub(crate) fn test_event(&mut self, event: u8) -> Run {
    if event == 2 {
      return self.end_main(TestEvent::Passed);
    }
    self.event = match event {
      1 => TestEvent::Started,
      3 => TestEvent::Skipped,
      4 => TestEvent::NoCase,
      _ => TestEvent::Waiting,
    };
    if event == 1 { Ok(()) } else { Err(Failure(Box::new(Cause::End))) }
  }

  pub(crate) fn set_title(&mut self) -> Run {
    let value = self.pop()?;
    let text = self.text(&value)?;
    let length = text.len().min(TITLE_LIMIT - 1);
    self.title = text.get(..length).unwrap_or(text).to_vec();
    Ok(())
  }
}
