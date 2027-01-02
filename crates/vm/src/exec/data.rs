//! Records, enums, function values, variables and the allocation of objects.

use crate::heap::{Heap, Object};
use crate::machine::{Machine, Run, fail, internal, out_of_memory};
use crate::value::{Kind, Value};

/// Fields that can live outside the heap at once.
const MAX_LOCAL_FIELDS: usize = 32768;

impl Machine<'_> {
  /// Every value that is still needed has to be on a stack or in a variable,
  /// because this can collect.
  pub(crate) fn allocate(&mut self, object: Object, cost: usize) -> Run<u32> {
    if self.heap.is_over(cost) {
      self.collect();
    }
    self.heap.insert(object, cost).map_err(|_| out_of_memory())
  }

  pub(crate) fn collect(&mut self) {
    self.mark_tasks();
    self.heap.sweep();
  }

  pub(crate) fn new_text(&mut self, bytes: Vec<u8>) -> Run<Value> {
    let cost = Heap::text_cost(bytes.len());
    Ok(Value::text(self.allocate(Object::Text(bytes.into_boxed_slice()), cost)?))
  }

  /// The bytes of a text or of a bool.
  pub(crate) fn bytes_of(&self, value: &Value) -> Option<&[u8]> {
    match value.kind {
      Kind::Text => self.heap.text(value.object),
      Kind::Bool => Some(if value.bits != 0 { b"true" } else { b"false" }),
      _ => None,
    }
  }

  pub(crate) fn text(&self, value: &Value) -> Run<&[u8]> {
    self.bytes_of(value).ok_or_else(|| internal("not a text"))
  }

  /// The object on the stack never changes.
  pub(crate) fn freeze(&mut self) -> Run {
    let value = self.top()?;
    if value.kind == Kind::Record {
      self.heap.freeze(value.object);
    }
    Ok(())
  }

  /// Changes the value on the stack for a copy of it.
  pub(crate) fn copy(&mut self, thaws: bool) -> Run {
    // Nothing keeps the objects of a copy that is not complete, so it cannot
    // collect in the middle.
    if self.heap.is_over_budget() {
      self.collect();
    }
    let value = self.top()?;
    let copy = self.heap.copy(value, thaws).map_err(|_| out_of_memory())?;
    self.pop()?;
    self.push(copy);
    Ok(())
  }

  /// The layout has the field of each value, in the order of the source.
  pub(crate) fn record(&mut self, start: usize, count: usize, local: bool) -> Run {
    let code = self.code;
    let layout = code.layouts.get(start..start + count).ok_or_else(|| internal("unknown layout"))?;
    let from = self.top_start(count)?;
    let base = self.task.fields.len();
    if local && base + count <= MAX_LOCAL_FIELDS {
      self.task.fields.resize(base + count, Value::default());
      let fields = self.task.fields.get_mut(base..).unwrap_or_default();
      place(fields, self.task.stack.get(from..).unwrap_or_default(), layout)?;
      self.task.stack.truncate(from);
      self.push(Value { bits: base as i64, ..Value::kind_only(Kind::Local) });
      return Ok(());
    }
    let mut fields = vec![Value::default(); count].into_boxed_slice();
    place(&mut fields, self.task.stack.get(from..).unwrap_or_default(), layout)?;
    let object = self.allocate(Object::Record(fields), Heap::record_cost(count))?;
    self.task.stack.truncate(from);
    self.push(Value::record(object));
    Ok(())
  }

  pub(crate) fn set_field(&mut self, index: usize) -> Run {
    let value = self.pop()?;
    let owner = self.pop()?;
    let record = if owner.kind == Kind::Record { self.heap.record_mut(owner.object) } else { None };
    let field = record.and_then(|fields| fields.get_mut(index));
    *field.ok_or_else(|| internal("unknown field"))? = value;
    Ok(())
  }

  pub(crate) fn get_field(&mut self, index: usize) -> Run {
    let owner = self.pop()?;
    let field = match owner.kind {
      Kind::Record => self.heap.record(owner.object).and_then(|fields| fields.get(index)),
      Kind::Local => self.task.fields.get(owner.bits as usize + index),
      _ => None,
    };
    let field = *field.ok_or_else(|| internal("unknown field"))?;
    self.push(field);
    Ok(())
  }

  pub(crate) fn variant(&mut self, tag: u8, payload: bool) -> Run {
    let value = if payload { self.pop()? } else { Value::default() };
    self.push(value.wrapped(tag));
    Ok(())
  }

  /// A method or a function, with the record that it takes first if `bound`.
  pub(crate) fn function_value(&mut self, function: u32, bound: bool) -> Run {
    let mut kept = None;
    if bound {
      let receiver = self.pop()?;
      if receiver.kind != Kind::Record {
        return Err(internal("receiver without a record"));
      }
      kept = Some(receiver.object);
    }
    self.push(Value::function(function, kept));
    Ok(())
  }

  #[inline]
  pub(crate) fn load(&mut self, slot: u32) -> Run {
    let value = *self.slot(slot)?;
    if value.kind == Kind::Moved {
      return Err(fail("Moved variable"));
    }
    self.push(value);
    Ok(())
  }

  /// Loads a struct and leaves its slot, and every other name of it, empty.
  pub(crate) fn take(&mut self, slot: u32) -> Run {
    self.load(slot)?;
    let moved = Value::kind_only(Kind::Moved);
    let value = std::mem::replace(self.slot(slot)?, moved);
    if value.kind != Kind::Record {
      return Ok(());
    }
    // Dead aliases and bound callbacks must not keep the old root alive.
    for other in self.task.slots.iter_mut().skip(self.task.base) {
      if other.kind == Kind::Record && other.object == value.object {
        *other = moved;
      }
    }
    Ok(())
  }

  pub(crate) fn global(&mut self, index: usize) -> Run {
    let value = *self.globals.get(index).ok_or_else(|| internal("unknown global"))?;
    if value.kind == Kind::Uninitialized {
      return Err(fail("Uninitialized global variable"));
    }
    self.push(value);
    Ok(())
  }

  pub(crate) fn set_global(&mut self, index: usize) -> Run {
    let value = self.pop()?;
    *self.globals.get_mut(index).ok_or_else(|| internal("unknown global"))? = value;
    Ok(())
  }

  /// Puts the last operands in another order.
  pub(crate) fn arrange(&mut self, start: usize, count: usize) -> Run {
    let code = self.code;
    let sources = code.layouts.get(start..start + count).ok_or_else(|| internal("unknown layout"))?;
    let from = self.top_start(count)?;
    let values = self.task.stack.get_mut(from..).unwrap_or_default();
    let mut old = [Value::default(); 255];
    let old = old.get_mut(..count).ok_or_else(|| internal("too many arguments"))?;
    old.copy_from_slice(values);
    for (value, &source) in values.iter_mut().zip(sources) {
      *value = *old.get(usize::from(source)).ok_or_else(|| internal("unknown argument"))?;
    }
    Ok(())
  }
}

fn place(fields: &mut [Value], values: &[Value], layout: &[u8]) -> Run {
  for (&field, &value) in layout.iter().zip(values) {
    *fields.get_mut(usize::from(field)).ok_or_else(|| internal("unknown field"))? = value;
  }
  Ok(())
}
