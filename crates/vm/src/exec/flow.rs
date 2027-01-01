//! Calls, loops and branches.

use std::num::NonZeroU32;

use peak_bytecode::program::{FAILURE_TAG, MAX_CALLS, MAX_MEMBERS};

use crate::machine::{Cause, Failure, Frame, Loop, Machine, Run, Walk, fail, internal, out_of_memory};
use crate::value::{Kind, Value};

const FAILED: u8 = FAILURE_TAG as u8;

impl Machine<'_> {
  /// The arguments are on the stack. A bound function takes its record first,
  /// and an indirect call drops the value that had the function.
  #[inline(always)]
  pub(crate) fn call(&mut self, function: usize, level: u16, receiver: Option<Value>, indirect: bool) -> Run {
    if self.task.frames.len() > MAX_CALLS {
      return Err(fail("Call depth exceeded"));
    }
    let code = *self.code.functions.get(function).ok_or_else(|| internal("unknown function"))?;
    let slots = code.slots as usize;
    let arguments = (code.parameters as usize).saturating_sub(usize::from(receiver.is_some()));
    let from = self.top_start(arguments)?;
    let task = &mut self.task;
    task.slots.try_reserve(slots).map_err(|_| out_of_memory())?;
    task.stack.try_reserve(code.operands).map_err(|_| out_of_memory())?;
    let base = task.slots.len();
    if let Some(receiver) = receiver {
      task.slots.push(receiver);
    }
    task.slots.extend(task.stack.iter().skip(from).copied());
    // Every parameter has a slot, as the verifier checks.
    if code.slots > code.parameters {
      task.slots.resize(base + slots, Value::default());
    }
    task.stack.truncate(from);
    if indirect {
      task.stack.pop();
    }
    let region = task.region + u32::from(level) + 1;
    // The decoder and the limit of calls keep these in 32 bits.
    task.frames.push(Frame {
      return_pc: task.pc as u32,
      base,
      stack: task.stack.len(),
      region,
      loops: task.loops.len() as u32,
      handlers: task.handlers.len() as u32,
      fields: task.fields.len() as u32,
    });
    task.base = base;
    task.region = region;
    self.check_region(region)?;
    self.task.pc = code.entry as usize;
    self.turn()
  }

  pub(crate) fn call_value(&mut self, count: usize, level: u16) -> Run {
    let method = self.operand(count)?;
    let function = method.as_function().ok_or_else(|| internal("unknown function"))? as usize;
    let receiver = (method.kind == Kind::Record).then(|| Value::record(method.object));
    self.call(function, level, receiver, true)
  }

  #[inline]
  pub(crate) fn leave_call(&mut self, result: Value) -> Run {
    let outside = || internal("return outside a function");
    let frame = self.task.frames.pop().ok_or_else(outside)?;
    let Some(&caller) = self.task.frames.last() else { return self.end_task(result) };
    if self.task.handlers.len() > frame.handlers as usize {
      self.drop_handlers(frame.handlers as usize);
    }
    let task = &mut self.task;
    task.stack.truncate(frame.stack);
    task.stack.push(result);
    task.slots.truncate(frame.base);
    task.loops.truncate(frame.loops as usize);
    task.fields.truncate(frame.fields as usize);
    task.pc = frame.return_pc as usize;
    task.base = caller.base;
    task.region = caller.region;
    Ok(())
  }

  pub(crate) fn if_variant(&mut self, tag: u8, binding: Option<NonZeroU32>, target: u32, level: u16) -> Run {
    let (found, inner) = self.pop()?.unwrapped();
    if found == tag {
      self.bind(binding, inner)?;
    }
    self.enter(level)?;
    if found != tag {
      self.task.pc = target as usize;
    }
    Ok(())
  }

  fn bind(&mut self, binding: Option<NonZeroU32>, value: Value) -> Run {
    match binding {
      Some(slot) => self.store(slot.get() - 1, value),
      None => Ok(()),
    }
  }

  pub(crate) fn match_variant(&mut self, table: usize, level: u16) -> Run {
    let (tag, inner) = self.pop()?.unwrapped();
    let code = self.code;
    let table = code.matches.get(table).ok_or_else(|| internal("unknown match"))?;
    let arm = table.arms.iter().find(|arm| arm.tag == u32::from(tag) || arm.tag == MAX_MEMBERS);
    let Some(arm) = arm else {
      self.task.pc = table.end as usize;
      return Ok(());
    };
    self.bind(arm.binding, inner)?;
    self.enter(level)?;
    self.task.pc = arm.target as usize;
    Ok(())
  }

  pub(crate) fn payload(&mut self, wanted: u32) -> Run {
    let (tag, inner) = self.pop()?.unwrapped();
    if u32::from(tag) != wanted {
      return Err(internal("another variant"));
    }
    self.push(inner);
    Ok(())
  }

  /// `when` is the value of the left side that decides the result.
  pub(crate) fn short_circuit(&mut self, when: bool, end: u32, level: u16) -> Run {
    if (self.top()?.bits != 0) == when {
      self.task.pc = end as usize;
      return Ok(());
    }
    self.pop()?;
    self.enter(level)
  }

  /// Runs the fallback of an error, or jumps over it with the value.
  pub(crate) fn catch(&mut self, binding: Option<NonZeroU32>, end: u32, level: u16) -> Run {
    let (tag, inner) = self.pop()?.unwrapped();
    if tag == FAILED {
      self.bind(binding, inner)?;
      return self.enter(level);
    }
    self.push(inner);
    self.task.pc = end as usize;
    Ok(())
  }

  pub(crate) fn unwrap_value(&mut self, option: bool) -> Run {
    let (tag, inner) = self.pop()?.unwrapped();
    if tag == FAILED {
      if option {
        return Err(fail("Expected a value but found None"));
      }
      let message = self.bytes_of(&inner).unwrap_or(b"Expected Ok but found an error");
      return Err(Failure(Box::new(Cause::Message(message.to_vec()))));
    }
    self.push(inner);
    Ok(())
  }

  /// The `?` operator returns an error from the function.
  pub(crate) fn try_value(&mut self) -> Run {
    let value = self.pop()?;
    let (tag, inner) = value.unwrapped();
    if tag == FAILED {
      return self.leave_call(value);
    }
    self.push(inner);
    Ok(())
  }

  fn start_loop(&mut self, walk: Walk) {
    let task = &mut self.task;
    task.loops.push(Loop {
      stack: task.stack.len(),
      fields: task.fields.len(),
      handlers: task.handlers.len(),
      walk,
    });
  }

  fn current_loop(&mut self) -> Run<&mut Loop> {
    self.task.loops.last_mut().ok_or_else(|| internal("no loop"))
  }

  pub(crate) fn forever(&mut self, level: u16) -> Run {
    self.start_loop(Walk::Forever);
    self.enter(level)
  }

  pub(crate) fn repeat(&mut self, body: u32, level: u16) -> Run {
    let fields = self.current_loop()?.fields;
    self.task.fields.truncate(fields);
    self.enter(level)?;
    self.task.pc = body as usize;
    self.turn()
  }

  pub(crate) fn range(&mut self, inclusive: bool, unsigned: bool) -> Run {
    let bias = if unsigned { i64::MIN } else { 0 };
    let mut last = self.pop()?.bits ^ bias;
    let index = self.pop()?.bits ^ bias;
    let running = if inclusive { index <= last } else { index < last };
    if !inclusive && running {
      last -= 1;
    }
    self.start_loop(Walk::Range { index, last, bias, running });
    Ok(())
  }

  /// Stores the next value of the innermost loop and goes to its body.
  #[inline]
  fn iterate(
    &mut self,
    pc: &mut usize,
    value: Value,
    fields: usize,
    slot: u32,
    body: u32,
    level: u16,
  ) -> Run {
    self.task.fields.truncate(fields);
    self.store(slot, value)?;
    self.enter(level)?;
    *pc = body as usize;
    self.turn()
  }

  #[inline]
  pub(crate) fn range_next(&mut self, pc: &mut usize, slot: u32, body: u32, level: u16) -> Run {
    let Some(Loop { walk: Walk::Range { index, last, bias, running }, fields, .. }) =
      self.task.loops.last_mut()
    else {
      return Err(internal("not a range"));
    };
    if !*running {
      self.task.loops.pop();
      return Ok(());
    }
    let value = *index ^ *bias;
    // Stop before the counter can overflow.
    *running = *index != *last;
    if *running {
      *index += 1;
    }
    let fields = *fields;
    self.iterate(pc, Value::number(value), fields, slot, body, level)
  }

  pub(crate) fn list_loop(&mut self) -> Run {
    let object = self.top()?.object;
    let length = self.heap.list(object).ok_or_else(|| internal("not a list"))?.items.len();
    self.start_loop(Walk::List { object, index: 0, length });
    Ok(())
  }

  /// Items added by the body are not visited, and the loop ends early if the
  /// list becomes shorter.
  #[inline]
  pub(crate) fn list_next(&mut self, pc: &mut usize, slot: u32, body: u32, level: u16) -> Run {
    let Some(Loop { walk: Walk::List { object, index, length }, fields, .. }) = self.task.loops.last_mut()
    else {
      return Err(internal("not a list loop"));
    };
    let list = self.heap.list(*object).ok_or_else(|| internal("not a list"))?;
    let item = if *index < *length { list.items.get(*index) } else { None };
    let Some(&item) = item else {
      self.task.loops.pop();
      return Ok(());
    };
    *index += 1;
    let fields = *fields;
    self.iterate(pc, item, fields, slot, body, level)
  }

  pub(crate) fn text_loop(&mut self) -> Run {
    let object = self.top()?.object;
    self.start_loop(Walk::Text { object, position: 0 });
    Ok(())
  }

  pub(crate) fn text_next(&mut self, slot: u32, body: u32, level: u16, bytes: bool) -> Run {
    let Some(Loop { walk: Walk::Text { object, position }, .. }) = self.task.loops.last_mut() else {
      return Err(internal("not a text loop"));
    };
    let text = self.heap.text(*object).ok_or_else(|| internal("not a text"))?;
    let rest = text.get(*position..).unwrap_or_default();
    let point = rest.first().map(|&first| {
      let (point, size) =
        if bytes { (u32::from(first), 1) } else { peak_bytecode::text::decode_character(rest) };
      *position += size;
      i64::from(point)
    });
    let fields = self.current_loop()?.fields;
    let Some(point) = point else {
      self.task.loops.pop();
      return Ok(());
    };
    let mut pc = self.task.pc;
    let done = self.iterate(&mut pc, Value::number(point), fields, slot, body, level);
    self.task.pc = pc;
    done
  }

  /// A break or a continue of the loop `distance` levels out.
  pub(crate) fn leave_loop(&mut self, distance: u8, target: u32, ends: bool) -> Run {
    let count = self.task.loops.len().checked_sub(distance.into());
    let count = count.ok_or_else(|| internal("unknown loop"))?;
    self.task.loops.truncate(count);
    let current = self.current_loop()?;
    let (stack, fields, handlers) = (current.stack, current.fields, current.handlers);
    self.drop_handlers(handlers);
    self.task.stack.truncate(stack);
    self.task.fields.truncate(fields);
    if ends {
      self.task.loops.pop();
    }
    self.task.pc = target as usize;
    Ok(())
  }
}
