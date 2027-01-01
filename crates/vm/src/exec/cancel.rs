//! Tasks that leave before their end.

use peak_bytecode::program::{FAILURE_TAG, SUCCESS_TAG};

use crate::exec::tasks::Unheard;
use crate::heap::{Heap, Object, Promise};
use crate::machine::{Handler, Machine, Run, SUSPENDED, State, Task, internal};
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
      // A Promise, which has nothing to leave.
      None => self.settle(target, error, Value::none()),
    }
  }

  /// The current task is at an `.await`. Whether someone cancelled it before.
  pub(crate) fn must_leave(&mut self) -> bool {
    match self.task.state {
      State::Leaving if !self.task.held => true,
      State::Running => {
        self.task.state = State::Waiting;
        false
      }
      _ => false,
    }
  }

  /// The current task goes on after an `.await`, or after what it called.
  pub(crate) fn arrive(&mut self) {
    let task = &mut self.task;
    if task.state == State::Waiting {
      task.state = State::Running;
    }
    task.held = false;
    task.arrived = false;
    if std::mem::take(&mut task.open)
      && let Some(value) = task.stack.last_mut()
    {
      *value = value.wrapped(SUCCESS_TAG as u8);
    }
  }

  /// The current task reached an `.await` after someone cancelled it.
  pub(crate) fn leave(&mut self) -> Run {
    self.task.state = State::Waiting;
    // It is not in any queue.
    self.task.awaiting = Some(SUSPENDED);
    let id = self.park(Task::default())?;
    self.remove(id)?;
    self.next_task()
  }

  /// Removes a task that waits, and the ones that only it has. One that runs
  /// leaves at its next `.await`.
  pub(crate) fn remove(&mut self, id: u32) -> Run {
    let mut left = vec![id];
    let mut parting = Vec::new();
    while let Some(id) = left.pop() {
      self.drop_claim(id)?;
      // The one that runs has an empty place.
      let task = match self.tasks.slot(id)? {
        Some(task) => task,
        None => &mut self.task,
      };
      match task.state {
        // Its thread leaves first.
        State::Waiting if task.launched => {
          task.state = State::Leaving;
          self.cancel_launched(id);
          continue;
        }
        // It already has what it waited for, so it leaves at its next one.
        State::Waiting if task.arrived => {
          task.state = State::Leaving;
          continue;
        }
        State::Waiting if !task.held => task.state = State::Parting,
        State::Waiting | State::Running => {
          task.state = State::Leaving;
          continue;
        }
        _ => continue,
      }
      let (owned, awaiting, index) = (task.owned.clone(), task.awaiting.take(), task.promise);
      for index in owned {
        left.extend(self.heap.promise_mut(index).and_then(|promise| promise.task));
      }
      let id = match awaiting {
        Some(index) => {
          if let Some(promise) = self.heap.promise_mut(index) {
            promise.waiting.retain(|&waiting| waiting != id);
          }
          id
        }
        // Its number is still in a queue, and it is free after its turn.
        None => {
          self.tasks.any_left = true;
          let gone = Task { state: State::Gone, ..Task::default() };
          let task = self.tasks.slot(id)?.replace(gone);
          let moved = self.tasks.place(task)?;
          if let Some(promise) = index.and_then(|index| self.heap.promise_mut(index)) {
            promise.task = Some(moved);
          }
          moved
        }
      };
      parting.push(id);
    }
    // The ones inside go first, so what they use is still open.
    parting.into_iter().rev().try_for_each(|id| self.part(id))
  }

  /// What the task asked of a shared cell goes to others, unless it is closing.
  fn drop_claim(&mut self, id: u32) -> Run {
    let Some(task) = self.tasks.slot(id)? else { return Ok(()) };
    if task.state != State::Waiting || task.held {
      return Ok(());
    }
    if let Some(claim) = task.claim.take()
      && !self.give_up(*claim)?
      && let Some(task) = self.tasks.slot(id)?
    {
      // It is not in any queue.
      task.awaiting = Some(SUSPENDED);
    }
    Ok(())
  }

  /// Ends a task that left its `.await`, or runs what closes its things. Before
  /// that, it waits for the tasks that only it had.
  pub(super) fn part(&mut self, id: u32) -> Run {
    let lost = || internal("a lost task");
    let slot = self.tasks.parked.get_mut(id as usize).ok_or_else(lost)?;
    let task = slot.as_mut().ok_or_else(lost)?;
    for &index in &task.owned {
      let Some(promise) = self.heap.promise_mut(index) else { continue };
      if promise.task.is_some() {
        promise.waiting.push(id);
        task.awaiting = Some(index);
        return Ok(());
      }
    }
    if std::mem::take(&mut task.open) {
      task.state = State::Closing;
      task.stack.push(Value::none());
      self.tasks.ready.push_back(id);
      return Ok(());
    }
    let task = slot.take().ok_or_else(lost)?;
    self.release(id);
    let captures = task.handlers.iter().filter(|handler| matches!(handler, Handler::Capture(_))).count();
    self.captures = self.captures.saturating_sub(captures);
    self.end_asked(task.generator)?;
    self.settle_cancelled(task.promise)
  }

  /// The last instruction of a task that closed its things.
  pub(crate) fn leave_closed(&mut self) -> Run {
    let promise = self.task.promise;
    let generator = self.task.generator.take();
    self.end_asked(generator)?;
    self.release(self.tasks.current);
    self.settle_cancelled(promise)?;
    self.next_task()
  }

  fn settle_cancelled(&mut self, promise: Option<u32>) -> Run {
    // The main code has no promise.
    let Some(index) = promise else {
      // The body of a parallel function has none either.
      return if self.is_child() { self.tasks.end_child() } else { Ok(()) };
    };
    let promise = self.heap.promise_mut(index).ok_or_else(|| internal("not a task"))?;
    if let Some(error) = promise.cancelled {
      return self.settle(index, error, Value::none());
    }
    // It has no result, so only the tasks that leave can go on.
    promise.task = None;
    for id in std::mem::take(&mut promise.waiting) {
      if self.tasks.slot(id)?.as_ref().is_some_and(|task| task.state == State::Parting) {
        self.resume_with(id, Value::default())?;
      }
    }
    Ok(())
  }

  /// The number of the main code is not for other tasks.
  fn release(&mut self, id: u32) {
    if id != 0 {
      self.tasks.free.push(id);
    }
  }

  /// Someone asked the program to leave: each task closes what it has. What is
  /// already closing goes on, with the tasks that it waits for.
  pub(crate) fn leave_all(&mut self) -> Run {
    self.tasks.leaving = true;
    let count = self.tasks.parked.len();
    let mut kept = vec![false; count];
    for start in 0..count {
      let task = self.tasks.parked.get(start).and_then(Option::as_ref);
      let closes = task.is_some_and(|task| task.held || task.state == State::Closing);
      let mut next = closes.then_some(start);
      while let Some(id) = next
        && let Some(seen) = kept.get_mut(id)
        && !std::mem::replace(seen, true)
      {
        let task = self.tasks.parked.get(id).and_then(Option::as_ref);
        let awaiting = task.and_then(|task| task.awaiting);
        let promise = awaiting.and_then(|index| self.heap.promise_mut(index));
        next = promise.and_then(|promise| promise.task).map(|id| id as usize);
      }
    }
    for task in self.tasks.parked.iter_mut().flatten().filter(|task| task.state == State::Running) {
      task.state = State::Leaving;
    }
    for (id, kept) in kept.into_iter().enumerate() {
      let waits = self.tasks.parked.get(id).and_then(Option::as_ref);
      // Its loop closes a generator that waits for it.
      if waits.is_some_and(|task| task.generator.is_some() && task.awaiting == Some(SUSPENDED)) {
        continue;
      }
      if waits.is_some_and(|task| task.held || (!kept && task.state == State::Waiting)) {
        self.remove(id as u32)?;
      }
    }
    Ok(())
  }

  /// A task that ends when the program gives its result.
  pub(crate) fn pending_task(&mut self) -> Run {
    let promise = self.allocate(Object::Task(Promise::default()), Heap::record_cost(1))?;
    self.push(Value::record(promise));
    Ok(())
  }

  pub(crate) fn settle_task(&mut self, unheard: u32) -> Run {
    let result = self.pop()?;
    let index = self.pop()?.object;
    let promise = self.heap.promise_mut(index).ok_or_else(|| internal("not a task"))?;
    let first = promise.result.is_none();
    if first {
      if unheard != 0 && !promise.awaited && result.unwrapped().0 == FAILURE_TAG as u8 {
        self.tasks.unheard.push(Unheard { promise: index, function: unheard, pc: self.task.pc });
      }
      self.settle(index, result, result.wrapped(SUCCESS_TAG as u8))?;
    }
    self.push(Value::boolean(first));
    Ok(())
  }
}
