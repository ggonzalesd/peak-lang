//! What a program asks of the host: files and processes.

use std::time::{Duration, Instant};

use peak_bytecode::program::TestEvent;
use peak_host::{Job, Reply};

use crate::exec::tasks::{Clock, NAP};
use crate::machine::{Machine, Run, Task, fail, internal};
use crate::value::Value;

/// The operation and its lists of numbers, texts and bytes.
const OPERANDS: usize = 4;
/// How often it looks at the input while it waits for the host.
const LOOK: Duration = Duration::from_millis(10);

fn broken() -> crate::machine::Failure {
  internal("an operation without its lists")
}

impl Machine<'_> {
  /// The lists stay on the stack, where the collector sees them, until the
  /// reply takes their place.
  pub(crate) fn ask_host(&mut self, waits: bool) -> Run {
    if waits && self.must_leave() {
      return self.leave();
    }
    let job = self.job()?;
    if !waits {
      let reply = self.tasks.host.call(&job);
      let lists = lists_of(&self.task)?;
      self.fill(lists, reply)?;
      self.task.stack.truncate(self.task.stack.len().saturating_sub(OPERANDS));
      self.push(Value::default());
      return Ok(());
    }
    // What a task that left asked for does not go before this.
    self.tasks.drop_left_jobs();
    let number = self.tasks.host.start(job);
    let id = self.park(Task::default())?;
    self.tasks.jobs.insert(number, id);
    self.next_task()
  }

  fn job(&self) -> Run<Job> {
    let from = self.task.stack.len().checked_sub(OPERANDS).ok_or_else(broken)?;
    let Some(&[operation, numbers, texts, bytes]) = self.task.stack.get(from..) else { return Err(broken()) };
    let text = |value: &Value| Ok(String::from_utf8_lossy(self.text(value)?).into_owned());
    Ok(Job {
      operation: text(&operation)?,
      numbers: self.list(numbers.object)?.items.iter().map(|item| item.bits).collect(),
      texts: self.list(texts.object)?.items.iter().map(text).collect::<Run<_>>()?,
      // They are `u8`, so nothing is lost.
      bytes: self.list(bytes.object)?.items.iter().map(|item| item.bits as u8).collect(),
    })
  }

  /// Puts the reply in the three lists.
  fn fill(&mut self, [numbers, texts, bytes]: [u32; 3], reply: Reply) -> Run {
    for list in [numbers, texts, bytes] {
      self.heap.list_mut(list).ok_or_else(broken)?.items.clear();
    }
    self.append(numbers, reply.numbers.len(), reply.numbers.into_iter().map(Value::number))?;
    self.append(bytes, reply.bytes.len(), reply.bytes.iter().map(|&byte| Value::number(byte.into())))?;
    for text in reply.texts {
      let text = self.new_text(text.into_bytes())?;
      // The list can collect when it grows, so the stack has the text too.
      self.push(text);
      self.append(texts, 1, std::iter::once(text))?;
      self.pop()?;
    }
    Ok(())
  }

  fn append(&mut self, list: u32, count: usize, values: impl Iterator<Item = Value>) -> Run {
    self.reserve_items(list, count)?;
    self.heap.list_mut(list).ok_or_else(broken)?.items.extend(values);
    Ok(())
  }

  /// Gives their replies to the tasks. It waits at most this time for the
  /// first one.
  pub(crate) fn receive(&mut self, time: Duration) -> Run {
    if self.tasks.jobs.is_empty() {
      return Ok(());
    }
    let mut time = time;
    while let Some((number, reply)) = self.tasks.host.wait(time) {
      time = Duration::ZERO;
      let Some(id) = self.tasks.jobs.remove(&number) else { continue };
      if self.tasks.forget(id) {
        continue;
      }
      let task = self.tasks.slot(id)?.as_ref().ok_or_else(broken)?;
      // Its result takes form when it is the task that runs.
      if task.foreign.is_some() {
        self.resume_with(id, Value::default())?;
        continue;
      }
      let lists = lists_of(task)?;
      self.fill(lists, reply)?;
      let task = self.tasks.slot(id)?.as_mut().ok_or_else(broken)?;
      task.stack.truncate(task.stack.len().saturating_sub(OPERANDS));
      self.resume_with(id, Value::default())?;
    }
    Ok(())
  }

  /// Waits for the host, and also for the input and the time. While the host
  /// works, the time of a test passes as the real one.
  pub(super) fn wait_for_host(&mut self, time: Option<u64>) -> Run {
    let start = Instant::now();
    let mut left = NAP;
    if let Some(time) = time {
      left = left.min(Duration::from_micros(time.saturating_sub(self.tasks.clock.now())));
    }
    if self.tasks.is_reading() {
      left = left.min(LOOK);
      self.next_line(Some(Duration::ZERO))?;
    }
    if self.tasks.ready.is_empty() {
      self.receive(left)?;
    }
    if let Clock::False(now) = &mut self.tasks.clock {
      *now = now.saturating_add(u64::try_from(start.elapsed().as_micros()).unwrap_or(0));
    }
    if self.is_interrupted() {
      self.show_waiting()?;
      return Err(fail("Interrupted"));
    }
    Ok(())
  }

  /// `return 2;` in the main code.
  pub(crate) fn finish_main(&mut self) -> Run {
    let status = self.pop()?.bits;
    let Ok(status) = u8::try_from(status) else {
      return Err(fail(&format!("The exit status goes from 0 to 255, so it cannot be {status}")));
    };
    self.tasks.status = status;
    self.end_main(TestEvent::Waiting)
  }
}

fn lists_of(task: &Task) -> Run<[u32; 3]> {
  match task.stack.as_slice() {
    [.., numbers, texts, bytes] => Ok([numbers.object, texts.object, bytes.object]),
    _ => Err(broken()),
  }
}
