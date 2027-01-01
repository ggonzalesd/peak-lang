//! Tasks that leave before their end.

use peak_bytecode::program::SUCCESS_TAG;

use crate::heap::{Heap, Object, Promise};
use crate::machine::{Handler, Machine, Run, State, Task, internal};
use crate::value::Value;

impl Machine<'_> {
  /// The task on the stack belongs to the next `.await` of this one.
  pub(crate) fn own_task(&mut self) -> Run {
    let task = self.top()?.object;
    let heap = &mut self.heap;
    self.task.owned.retain(|&index| heap.promise_mut(index).is_some_and(|promise| promise.task.is_some()));
    self.task.owned.push(task);
    Ok(())
  }

  /// Leaves on the stack a task that ends when the other one has left.
  pub(crate) fn cancel_task(&mut self) -> Run {
    // Both stay on the stack while the allocation may collect.
    let asked = self.allocate(Object::Task(Promise::default()), Heap::record_cost(1))?;
    let error = self.pop()?;
    let target = self.pop()?.object;
    self.push(Value::record(asked));
    let promise = self.heap.promise_mut(target).ok_or_else(|| internal("not a task"))?;
    // Who cancels gets the result, even if it is an error.
    promise.awaited = true;
    if let Some(result) = promise.result {
      return self.settle(asked, result.wrapped(SUCCESS_TAG as u8), Value::default());
    }
    promise.cancels.push(asked);
    promise.cancelled.get_or_insert(error);
    match promise.task {
      Some(id) => self.remove(id),
      None => Ok(()),
    }
  }

  /// The current task reached an `.await` after someone cancelled it.
  pub(super) fn leave(&mut self) -> Run {
    self.task.state = State::Waiting;
    let id = self.park(Task::default())?;
    self.remove(id)?;
    // It was not in any queue.
    if self.tasks.slot(id)?.take().is_some() {
      self.tasks.free.push(id);
    }
    self.next_task()
  }

  /// Removes a task that waits, and the ones that only it has. One that runs
  /// leaves at its next `.await`.
  fn remove(&mut self, id: u32) -> Run {
    let mut left = vec![id];
    while let Some(id) = left.pop() {
      // The one that runs has an empty place.
      let task = match self.tasks.slot(id)? {
        Some(task) => task,
        None => &mut self.task,
      };
      match task.state {
        State::Waiting => {}
        State::Running => {
          task.state = State::Leaving;
          continue;
        }
        State::Leaving | State::Gone => continue,
      }
      let task = std::mem::replace(task, Task { state: State::Gone, ..Task::default() });
      for &index in &task.owned {
        left.extend(self.heap.promise_mut(index).and_then(|promise| promise.task));
      }
      // Otherwise its number is in a queue, and it is free after its turn.
      if let Some(promise) = task.awaiting.and_then(|index| self.heap.promise_mut(index)) {
        promise.waiting.retain(|&waiting| waiting != id);
        *self.tasks.slot(id)? = None;
        self.tasks.free.push(id);
      }
      let captures = task.handlers.iter().filter(|handler| matches!(handler, Handler::Capture(_))).count();
      self.captures = self.captures.saturating_sub(captures);
      let index = task.promise.ok_or_else(|| internal("the main code left"))?;
      let error = self.heap.promise_mut(index).and_then(|promise| promise.cancelled);
      // Nobody else has the ones without an error.
      self.settle(index, error.unwrap_or_default(), Value::none())?;
    }
    Ok(())
  }
}
