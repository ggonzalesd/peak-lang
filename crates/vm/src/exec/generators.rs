//! Generators: tasks that give a value to who asks for it, and then wait for
//! the next time. One with `waits` goes through the event loop.

use peak_bytecode::program::{MAX_CALLS, SUCCESS_TAG};

use crate::heap::{Heap, Object, Promise};
use crate::machine::{Frame, Generator, Machine, Run, SUSPENDED, State, Task, fail, internal};
use crate::value::Value;

fn lost() -> crate::machine::Failure {
  internal("a lost generator")
}

impl Machine<'_> {
  /// The current call becomes a generator, and its caller gets it.
  pub(crate) fn begin_generator(&mut self, waits: bool, output: bool) -> Run {
    // The parameters are still in the caller, where the collector sees them.
    let promise = self.allocate(Object::Task(Promise::default()), Heap::record_cost(1))?;
    self.push(Value::record(promise));
    let mut parts = vec![Value::record(promise)];
    let output = match output {
      true => Some(self.allocate(Object::Task(Promise::default()), Heap::record_cost(1))?),
      false => None,
    };
    if let Some(output) = output {
      self.push(Value::record(output));
      parts.push(Value::record(output));
    }
    let cost = Heap::record_cost(parts.len());
    let given = self.allocate(Object::Record(parts.as_slice().into()), cost)?;
    if output.is_some() {
      self.pop()?;
    }
    self.pop()?;
    let mut task = Task {
      pc: self.task.pc,
      promise: Some(promise),
      awaiting: Some(SUSPENDED),
      state: State::Waiting,
      generator: Some(Box::new(Generator { waits, output, ..Generator::default() })),
      ..Task::default()
    };
    task.slots = self.task.slots.split_off(self.task.base);
    task.frames.push(Frame::default());
    self.leave_call(Value::record(given))?;
    let id = self.tasks.place(Some(task))?;
    self.heap.promise_mut(promise).ok_or_else(lost)?.task = Some(id);
    Ok(())
  }

  /// The last value, just before the generator ends.
  pub(crate) fn keep_output(&mut self) -> Run {
    let value = self.pop()?;
    let output = self.task.generator.as_ref().and_then(|generator| generator.output);
    self.settle(output.ok_or_else(lost)?, value, Value::none())
  }

  /// A generator that failed or that someone closed has no last value.
  pub(crate) fn read_output(&mut self) -> Run {
    let index = self.pop()?.object;
    let result = self.heap.promise_mut(index).ok_or_else(lost)?.result;
    self.push(result.map_or(Value::none(), |value| value.wrapped(SUCCESS_TAG as u8)));
    Ok(())
  }

  /// The number of a generator, or None if it has ended.
  fn generator(&mut self) -> Run<(u32, Option<u32>)> {
    let index = self.pop()?.object;
    let promise = self.heap.promise_mut(index).ok_or_else(lost)?;
    match (&promise.result, promise.task) {
      (None, Some(id)) => Ok((index, Some(id))),
      (Some(_), _) => Ok((index, None)),
      (None, None) => Err(lost()),
    }
  }

  /// Whether it waits for someone to ask.
  fn is_suspended(&mut self, id: u32) -> Run<bool> {
    Ok(self.tasks.slot(id)?.as_ref().is_some_and(|task| task.awaiting == Some(SUSPENDED)))
  }

  /// Runs a generator now. The current task goes on after it.
  fn enter_generator(&mut self, id: u32) -> Run {
    if self.tasks.callers.len() + self.task.frames.len() > MAX_CALLS {
      return Err(fail("Call depth exceeded"));
    }
    let mut task = self.tasks.slot(id)?.take().ok_or_else(lost)?;
    task.awaiting = None;
    let caller = self.park(task)?;
    self.tasks.callers.push(caller);
    self.tasks.current = id;
    Ok(())
  }

  pub(crate) fn resume_generator(&mut self) -> Run {
    let (_, Some(id)) = self.generator()? else {
      self.push(Value::none());
      return Ok(());
    };
    if !self.is_suspended(id)? {
      return Err(fail("This generator is already running"));
    }
    self.enter_generator(id)?;
    self.task.state = State::Running;
    if std::mem::take(&mut self.task.open) {
      self.push(Value::boolean(true));
    }
    Ok(())
  }

  pub(crate) fn retire_generator(&mut self) -> Run {
    let (index, id) = self.generator()?;
    self.push(Value::default());
    let Some(id) = id else { return Ok(()) };
    if !self.is_suspended(id)? {
      return Err(fail("This generator is already running"));
    }
    if self.tasks.slot(id)?.as_ref().is_some_and(|task| !task.open) {
      // It has nothing to close, because it never started.
      *self.tasks.slot(id)? = None;
      self.tasks.free.push(id);
      return self.settle(index, Value::none(), Value::none());
    }
    self.enter_generator(id)?;
    self.task.state = State::Closing;
    self.task.open = false;
    self.push(Value::boolean(false));
    Ok(())
  }

  /// Leaves on the stack a task that ends with the next value, or when the
  /// generator has closed.
  pub(crate) fn advance_generator(&mut self, closes: bool) -> Run {
    // The generator stays on the stack while the allocation may collect.
    let asked = self.allocate(Object::Task(Promise::default()), Heap::record_cost(1))?;
    let (index, id) = self.generator()?;
    self.push(Value::record(asked));
    let Some(id) = id else { return self.settle(asked, Value::none(), Value::none()) };
    if closes {
      let promise = self.heap.promise_mut(index).ok_or_else(lost)?;
      promise.cancels.push(asked);
      promise.cancelled = Some(Value::none());
      return self.remove(id);
    }
    let suspended = self.is_suspended(id)?;
    let task = match self.tasks.slot(id)? {
      Some(task) => task,
      None => &mut self.task,
    };
    task.generator.as_mut().ok_or_else(lost)?.asked.push_back(asked);
    if suspended {
      task.awaiting = None;
      if task.open {
        task.stack.push(Value::boolean(true));
      }
      self.tasks.ready.push_back(id);
    }
    Ok(())
  }

  pub(crate) fn yield_value(&mut self) -> Run {
    let value = self.pop()?.wrapped(SUCCESS_TAG as u8);
    let waits = self.task.generator.as_ref().ok_or_else(lost)?.waits;
    self.task.open = true;
    if self.must_leave() {
      return self.leave();
    }
    self.task.awaiting = Some(SUSPENDED);
    if !waits {
      self.answer(value)?;
      self.park(Task::default())?;
      return self.next_task();
    }
    self.answer(value)?;
    let more = self.task.generator.as_ref().is_some_and(|generator| !generator.asked.is_empty());
    if more {
      self.task.awaiting = None;
      self.push(Value::boolean(true));
    }
    let id = self.park(Task::default())?;
    if more {
      self.tasks.ready.push_back(id);
    }
    self.next_task()
  }

  /// Gives the next value to who asked first.
  fn answer(&mut self, value: Value) -> Run {
    let generator = self.task.generator.as_mut().ok_or_else(lost)?;
    if generator.waits {
      return match generator.asked.pop_front() {
        Some(asked) => self.settle(asked, value, Value::none()),
        None => Ok(()),
      };
    }
    let caller = *self.tasks.callers.last().ok_or_else(lost)?;
    self.tasks.slot(caller)?.as_mut().ok_or_else(lost)?.stack.push(value);
    Ok(())
  }

  /// The generator returned, perhaps with a last value.
  pub(super) fn end_generator(&mut self, value: Value) -> Run {
    self.answer(value)?;
    let index = self.task.promise.ok_or_else(lost)?;
    let generator = self.task.generator.take();
    self.tasks.free.push(self.tasks.current);
    self.settle(index, Value::none(), Value::none())?;
    self.end_asked(generator)?;
    self.next_task()
  }

  /// There are no more values for the ones that asked.
  pub(super) fn end_asked(&mut self, generator: Option<Box<Generator>>) -> Run {
    for asked in generator.map(|generator| generator.asked).unwrap_or_default() {
      self.settle(asked, Value::none(), Value::none())?;
    }
    Ok(())
  }
}
