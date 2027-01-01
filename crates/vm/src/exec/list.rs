//! Lists and arrays.

use std::cmp::Ordering;

use peak_bytecode::list::{LIST_METHODS, ListOperation};
use peak_bytecode::number::{self, Number};
use peak_bytecode::program::{Type, types};
use peak_bytecode::text::encode_character;

use crate::heap::{Heap, List, Object};
use crate::machine::{Failure, Machine, Run, fail, internal, out_of_memory};
use crate::value::Value;

fn position_message(index: i64, length: usize) -> Vec<u8> {
  std::format!("Position {index} does not exist, the length is {length}").into_bytes()
}

fn position_error(index: i64, length: usize) -> Failure {
  fail(&String::from_utf8_lossy(&position_message(index, length)))
}

/// NaN goes last because every comparison with it is false.
fn compare_reals(left: f64, right: f64) -> Ordering {
  left.partial_cmp(&right).unwrap_or_else(|| left.is_nan().cmp(&right.is_nan()))
}

fn not_a_list() -> Failure {
  internal("not a list")
}

impl Machine<'_> {
  pub(super) fn list(&self, object: u32) -> Run<&List> {
    self.heap.list(object).ok_or_else(not_a_list)
  }

  fn items(&mut self, object: u32) -> Run<&mut Vec<Value>> {
    self.heap.list_mut(object).map(|list| &mut list.items).ok_or_else(not_a_list)
  }

  /// The new list has to be on the stack before the next allocation.
  pub(crate) fn new_list(&mut self, capacity: usize) -> Run<Value> {
    let object = self.allocate(Object::List(List::default()), Heap::record_cost(0))?;
    if capacity > 0 {
      self.heap.resize(object, capacity).ok_or_else(out_of_memory)?;
    }
    Ok(Value::record(object))
  }

  /// Makes room for `extra` items in a list that is on the stack.
  pub(crate) fn reserve_items(&mut self, object: u32, extra: usize) -> Run {
    let list = self.list(object)?;
    let (length, capacity) = (list.items.len(), list.capacity);
    if extra <= capacity - length {
      return Ok(());
    }
    if self.heap.is_over_budget() {
      self.collect();
    }
    let capacity = capacity.saturating_mul(2).max(length.saturating_add(extra)).max(4);
    self.heap.resize(object, capacity).ok_or_else(out_of_memory)
  }

  pub(crate) fn make_list(&mut self, count: usize) -> Run {
    let from = self.top_start(count)?;
    let result = self.new_list(count)?;
    let list = self.heap.list_mut(result.object).ok_or_else(not_a_list)?;
    list.items.extend_from_slice(self.task.stack.get(from..).unwrap_or_default());
    self.task.stack.truncate(from);
    self.push(result);
    Ok(())
  }

  /// A list with one value repeated. `length` is the one of an array, or zero.
  pub(crate) fn fill_list(&mut self, length: u32) -> Run {
    let count = self.top()?.bits;
    let count = usize::try_from(count).map_err(|_| fail("Negative length"))?;
    if length != 0 && count != length as usize {
      return Err(fail("Wrong array length"));
    }
    let result = self.new_list(count)?;
    self.pop()?;
    let value = self.pop()?;
    self.items(result.object)?.resize(count, value);
    self.push(result);
    Ok(())
  }

  /// The list and the position below `above` operands, and the element if it
  /// exists.
  fn element(&self, above: usize) -> Run<(u32, i64, Option<Value>)> {
    let list = self.operand(above + 1)?.object;
    let index = self.operand(above)?.bits;
    let item = usize::try_from(index).ok().and_then(|at| self.list(list).ok()?.items.get(at));
    Ok((list, index, item.copied()))
  }

  fn require_element(&self, above: usize) -> Run<Value> {
    let (list, index, item) = self.element(above)?;
    match item {
      Some(item) => Ok(item),
      None => Err(position_error(index, self.list(list)?.items.len())),
    }
  }

  pub(crate) fn list_get(&mut self) -> Run {
    let (_, _, item) = self.element(0)?;
    let value = item.map_or_else(Value::none, |item| item.wrapped(0));
    self.pop()?;
    self.pop()?;
    self.push(value);
    Ok(())
  }

  pub(crate) fn list_take(&mut self) -> Run {
    let value = self.require_element(0)?;
    self.pop()?;
    self.pop()?;
    self.push(value);
    Ok(())
  }

  pub(crate) fn list_peek(&mut self) -> Run {
    let value = self.require_element(0)?;
    self.push(value);
    Ok(())
  }

  pub(crate) fn list_set(&mut self) -> Run {
    self.require_element(1)?;
    let value = self.pop()?;
    let index = self.pop()?.bits as usize;
    let list = self.pop()?.object;
    let item = self.items(list)?.get_mut(index);
    *item.ok_or_else(|| internal("unknown position"))? = value;
    Ok(())
  }

  pub(crate) fn list_method(&mut self, method: ListOperation, element: Type) -> Run {
    let shape = LIST_METHODS.get(method as usize).ok_or_else(|| internal("unknown method"))?;
    // Operands stay on the stack because the result can trigger a collection.
    let from = self.top_start(shape.parameters.len() + 1)?;
    let mut operands = [Value::default(); 3];
    for (operand, &value) in operands.iter_mut().zip(self.task.stack.iter().skip(from)) {
      *operand = value;
    }
    let result = self.list_result(method, element, &operands)?;
    self.task.stack.truncate(from);
    self.push(result);
    Ok(())
  }

  fn list_result(&mut self, method: ListOperation, element: Type, operands: &[Value; 3]) -> Run<Value> {
    use ListOperation as Method;
    let [owner, first, second] = *operands;
    let object = owner.object;
    let list = self.list(object)?;
    let (length, capacity) = (list.items.len(), list.capacity);
    // Only the methods with a position read it.
    let index = first.bits;
    let at = usize::try_from(index).ok().filter(|&at| at < length);
    let number = |number: usize| Value::number(number as i64);
    let nothing = Value::default();
    Ok(match method {
      Method::Length => number(length),
      Method::Capacity => number(capacity),
      Method::IsEmpty => Value::boolean(length == 0),
      Method::Reserve => {
        let extra = usize::try_from(index).map_err(|_| fail("Negative length"))?;
        self.reserve_items(object, extra)?;
        nothing
      }
      Method::Push => self.insert_item(object, length, first)?,
      Method::Insert => {
        let at = usize::try_from(index).ok().filter(|&at| at <= length);
        let at = at.ok_or_else(|| position_error(index, length))?;
        self.insert_item(object, at, second)?
      }
      Method::Extend => self.extend(object, first.object)?,
      Method::Pop => self.take_item(object, length.checked_sub(1))?,
      Method::Remove => self.take_item(object, at)?,
      Method::Clear => {
        self.items(object)?.clear();
        nothing
      }
      Method::Contains => Value::boolean(self.find_item(object, element, first)?.is_some()),
      Method::IndexOf => self.find_item(object, element, first)?.map_or_else(Value::none, number),
      Method::First | Method::Last => {
        let item = if method == Method::First { list.items.first() } else { list.items.last() };
        item.map_or_else(Value::none, |item| item.wrapped(0))
      }
      Method::Sort => self.sort(object, element)?,
      Method::Reverse => {
        self.items(object)?.reverse();
        nothing
      }
      Method::Clone => self.copy_items(object, 0, length)?,
      Method::Slice => {
        let start = usize::try_from(index).ok();
        let stop = usize::try_from(second.bits).ok().filter(|&stop| stop <= length);
        match start.zip(stop).filter(|(start, stop)| start <= stop) {
          Some((start, stop)) => self.copy_items(object, start, stop - start)?,
          None => Value::none(),
        }
      }
      Method::Set => match at.and_then(|at| self.items(object).ok()?.get_mut(at)) {
        Some(item) => {
          *item = second;
          nothing
        }
        None => self.new_error(0, position_message(index, length))?,
      },
      Method::Join => self.join(object, element, &first)?,
    })
  }

  fn insert_item(&mut self, object: u32, at: usize, value: Value) -> Run<Value> {
    self.reserve_items(object, 1)?;
    let items = self.items(object)?;
    if at > items.len() {
      return Err(internal("unknown position"));
    }
    items.insert(at, value);
    Ok(Value::default())
  }

  fn take_item(&mut self, object: u32, at: Option<usize>) -> Run<Value> {
    let items = self.items(object)?;
    Ok(match at.filter(|&at| at < items.len()) {
      Some(at) => items.remove(at).wrapped(0),
      None => Value::none(),
    })
  }

  /// The other list can be the same one.
  fn extend(&mut self, object: u32, other: u32) -> Run<Value> {
    let extra = self.list(other)?.items.len();
    self.reserve_items(object, extra)?;
    if object == other {
      self.items(object)?.extend_from_within(..);
      return Ok(Value::default());
    }
    let added = std::mem::take(self.items(other)?);
    self.items(object)?.extend_from_slice(&added);
    *self.items(other)? = added;
    Ok(Value::default())
  }

  fn copy_items(&mut self, object: u32, start: usize, count: usize) -> Run<Value> {
    let result = self.new_list(count)?;
    let items = std::mem::take(self.items(object)?);
    let part = items.get(start..start + count).unwrap_or_default();
    self.items(result.object)?.extend_from_slice(part);
    *self.items(object)? = items;
    Ok(result)
  }

  fn find_item(&self, object: u32, element: Type, value: Value) -> Run<Option<usize>> {
    let items = &self.list(object)?.items;
    if matches!(element, types::TEXT | types::DECIMAL) {
      let text = self.text(&value)?;
      return Ok(items.iter().position(|item| self.bytes_of(item) == Some(text)));
    }
    let equal = |item: &Value| number::compare(element, b'=', Number(item.bits), Number(value.bits));
    Ok(items.iter().position(equal))
  }

  fn sort(&mut self, object: u32, element: Type) -> Run<Value> {
    // The items move out to read their texts while they move.
    let mut items = std::mem::take(self.items(object)?);
    match element {
      types::TEXT => items.sort_by(|a, b| self.bytes_of(a).cmp(&self.bytes_of(b))),
      types::DECIMAL => items.sort_by_cached_key(|item| self.decimal(item).ok()),
      types::U64 => items.sort_by_key(|item| item.bits.cast_unsigned()),
      types::F32 | types::F64 => {
        items.sort_by(|a, b| compare_reals(Number(a.bits).real(), Number(b.bits).real()));
      }
      _ => items.sort_by_key(|item| item.bits),
    }
    *self.items(object)? = items;
    Ok(Value::default())
  }

  fn join(&mut self, object: u32, element: Type, separator: &Value) -> Run<Value> {
    let gap = self.text(separator)?;
    let mut text = Vec::new();
    let mut letter = Vec::new();
    for (index, item) in self.list(object)?.items.iter().enumerate() {
      let part = if element == types::CHAR {
        letter.clear();
        encode_character(item.bits as u32, &mut letter);
        &letter[..]
      } else {
        self.text(item)?
      };
      let gap = if index > 0 { gap } else { b"" };
      let size = part.len().checked_add(gap.len()).ok_or_else(out_of_memory)?;
      text.try_reserve(size).map_err(|_| out_of_memory())?;
      text.extend_from_slice(gap);
      text.extend_from_slice(part);
    }
    self.new_text(text)
  }
}
