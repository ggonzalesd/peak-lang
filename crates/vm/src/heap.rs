//! The objects of a program: records, texts and lists, which a value names by
//! an index. Unused ones are collected by mark and sweep.

use crate::value::{Kind, Value};

const INITIAL_BUDGET: usize = 4096;
/// The C counts costs in values of 32 bytes.
const VALUE_BYTES: usize = 32;

pub(crate) enum Object {
  Free,
  Record(Box<[Value]>),
  Text(Box<[u8]>),
  /// Arrays are lists that never change their length.
  List(List),
  Task(Promise),
}

/// What the program has of a task. The machine has the rest.
#[derive(Default)]
pub(crate) struct Promise {
  pub result: Option<Value>,
  /// Tasks that wait for it.
  pub waiting: Vec<u32>,
  pub awaited: bool,
  /// The number of the task while it runs.
  pub task: Option<u32>,
  /// What it gives if it leaves.
  pub cancelled: Option<Value>,
  /// The promises of the calls to `cancel`.
  pub cancels: Vec<u32>,
}

#[derive(Default)]
pub(crate) struct List {
  pub items: Vec<Value>,
  /// Programs can read it, so it does not depend on the vector.
  pub capacity: usize,
}

struct Entry {
  object: Object,
  cost: usize,
  marked: bool,
}

/// The heap has no room for another object.
#[derive(Debug)]
pub(crate) struct Full;

pub(crate) struct Heap {
  entries: Vec<Entry>,
  free: Vec<u32>,
  /// The first entries are the constants, which stay.
  pinned: usize,
  live: usize,
  budget: usize,
  /// Marked objects whose members are not marked yet.
  pending: Vec<u32>,
}

impl Heap {
  /// The constants get the indices from zero.
  pub fn new(constants: &[Box<[u8]>]) -> Self {
    let entries =
      constants.iter().map(|bytes| Entry { object: Object::Text(bytes.clone()), cost: 0, marked: true });
    Self {
      entries: entries.collect(),
      free: Vec::new(),
      pinned: constants.len(),
      live: 0,
      budget: INITIAL_BUDGET,
      pending: Vec::new(),
    }
  }

  pub fn record_cost(fields: usize) -> usize {
    fields + usize::from(fields == 0)
  }

  /// The C keeps a zero after the bytes.
  pub fn text_cost(length: usize) -> usize {
    (length + 1) / VALUE_BYTES + 1
  }

  /// True if a new object of this cost should wait for a collection.
  pub fn is_over(&self, cost: usize) -> bool {
    self.live > self.budget || cost > self.budget - self.live
  }

  pub fn is_over_budget(&self) -> bool {
    self.live > self.budget
  }

  pub fn insert(&mut self, object: Object, cost: usize) -> Result<u32, Full> {
    let entry = Entry { object, cost, marked: false };
    self.live = self.live.saturating_add(cost);
    if let Some(index) = self.free.pop() {
      let slot = self.entries.get_mut(index as usize).ok_or(Full)?;
      *slot = entry;
      return Ok(index);
    }
    let index = u32::try_from(self.entries.len()).map_err(|_| Full)?;
    self.entries.try_reserve(1).map_err(|_| Full)?;
    self.entries.push(entry);
    Ok(index)
  }

  pub fn mark(&mut self, values: &[Value]) {
    for value in values {
      mark_value(&mut self.entries, &mut self.pending, *value);
    }
  }

  pub fn is_marked(&self, index: u32) -> bool {
    self.entries.get(index as usize).is_some_and(|entry| entry.marked)
  }

  /// Marks all that the marked objects reach.
  pub fn trace(&mut self) {
    // The members of each object are taken out while they are marked.
    while let Some(index) = self.pending.pop() {
      let Some(entry) = self.entries.get_mut(index as usize) else { continue };
      let object = std::mem::replace(&mut entry.object, Object::Free);
      match &object {
        Object::Record(fields) => self.mark(fields),
        Object::List(list) => self.mark(&list.items),
        Object::Task(promise) => {
          self.mark(promise.result.as_slice());
          self.mark(promise.cancelled.as_slice());
          for &cancel in &promise.cancels {
            self.mark(&[Value::record(cancel)]);
          }
        }
        Object::Free | Object::Text(_) => {}
      }
      if let Some(entry) = self.entries.get_mut(index as usize) {
        entry.object = object;
      }
    }
  }

  /// Frees what the marked roots cannot reach.
  pub fn sweep(&mut self) {
    self.trace();
    for (index, entry) in self.entries.iter_mut().enumerate().skip(self.pinned) {
      if entry.marked {
        entry.marked = false;
      } else if !matches!(entry.object, Object::Free) {
        entry.object = Object::Free;
        self.live = self.live.saturating_sub(entry.cost);
        // Indices fit in 32 bits, as insert checks.
        self.free.push(index as u32);
      }
    }
    self.budget = self.live.saturating_mul(2).max(INITIAL_BUDGET);
  }

  fn object(&self, index: u32) -> Option<&Object> {
    self.entries.get(index as usize).map(|entry| &entry.object)
  }

  pub fn text(&self, index: u32) -> Option<&[u8]> {
    match self.object(index)? {
      Object::Text(bytes) => Some(bytes),
      _ => None,
    }
  }

  pub fn record(&self, index: u32) -> Option<&[Value]> {
    match self.object(index)? {
      Object::Record(fields) => Some(fields),
      _ => None,
    }
  }

  pub fn record_mut(&mut self, index: u32) -> Option<&mut [Value]> {
    match &mut self.entries.get_mut(index as usize)?.object {
      Object::Record(fields) => Some(fields),
      _ => None,
    }
  }

  pub fn promise_mut(&mut self, index: u32) -> Option<&mut Promise> {
    match &mut self.entries.get_mut(index as usize)?.object {
      Object::Task(promise) => Some(promise),
      _ => None,
    }
  }

  pub fn list(&self, index: u32) -> Option<&List> {
    match self.object(index)? {
      Object::List(list) => Some(list),
      _ => None,
    }
  }

  pub fn list_mut(&mut self, index: u32) -> Option<&mut List> {
    match &mut self.entries.get_mut(index as usize)?.object {
      Object::List(list) => Some(list),
      _ => None,
    }
  }

  /// Gives a list room for `capacity` items. Returns `None` if there is no
  /// memory for them.
  pub fn resize(&mut self, index: u32, capacity: usize) -> Option<()> {
    // A limit for values of 32 bytes, kept so that programs do not change.
    if capacity > usize::MAX / 4 / VALUE_BYTES {
      return None;
    }
    let entry = self.entries.get_mut(index as usize)?;
    let Object::List(list) = &mut entry.object else { return None };
    list.items.try_reserve_exact(capacity.saturating_sub(list.items.len())).ok()?;
    let added = capacity.saturating_sub(list.capacity);
    list.capacity = capacity;
    entry.cost = entry.cost.saturating_add(added);
    self.live = self.live.saturating_add(added);
    Some(())
  }

  /// Objects that are not free.
  #[cfg(test)]
  pub fn count(&self) -> usize {
    self.entries.iter().filter(|entry| !matches!(entry.object, Object::Free)).count()
  }
}

fn mark_value(entries: &mut [Entry], pending: &mut Vec<u32>, value: Value) {
  if !matches!(value.kind, Kind::Record | Kind::Text) {
    return;
  }
  if let Some(entry) = entries.get_mut(value.object as usize)
    && !entry.marked
  {
    entry.marked = true;
    pending.push(value.object);
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn text(heap: &mut Heap, bytes: &[u8]) -> Value {
    Value::text(heap.insert(Object::Text(bytes.into()), 1).unwrap())
  }

  fn record(heap: &mut Heap, fields: &[Value]) -> Value {
    Value::record(heap.insert(Object::Record(fields.into()), 1).unwrap())
  }

  #[test]
  fn keeps_what_the_roots_reach() {
    let mut heap = Heap::new(&[b"constant".to_vec().into()]);
    let inner = text(&mut heap, b"inner");
    let lost = text(&mut heap, b"lost");
    let outer = record(&mut heap, &[inner, Value::number(i64::from(lost.object))]);
    let list = heap.insert(Object::List(List { items: vec![outer], capacity: 1 }), 2).unwrap();
    heap.mark(&[Value::record(list)]);
    heap.sweep();
    assert_eq!(heap.count(), 4);
    assert_eq!(heap.text(inner.object), Some(&b"inner"[..]));
    assert_eq!(heap.text(lost.object), None);
    assert_eq!(heap.text(0), Some(&b"constant"[..]));
    // The free index is used again.
    assert_eq!(text(&mut heap, b"new").object, lost.object);
    heap.sweep();
    assert_eq!(heap.count(), 1);
    assert_eq!(heap.live, 0);
  }

  #[test]
  fn collects_cycles_and_long_chains() {
    let mut heap = Heap::new(&[]);
    let mut last = record(&mut heap, &[Value::default()]);
    let first = last;
    for _ in 0..1_000_000 {
      last = record(&mut heap, &[last]);
    }
    heap.record_mut(first.object).unwrap()[0] = last;
    heap.mark(&[last]);
    heap.sweep();
    assert_eq!(heap.count(), 1_000_001);
    heap.sweep();
    assert_eq!(heap.count(), 0);
  }

  #[test]
  fn the_budget_follows_the_live_objects() {
    let mut heap = Heap::new(&[]);
    assert!(!heap.is_over(INITIAL_BUDGET));
    assert!(heap.is_over(INITIAL_BUDGET + 1));
    let big = Value::text(heap.insert(Object::Text(Box::default()), 10_000).unwrap());
    heap.mark(&[big]);
    heap.sweep();
    assert!(!heap.is_over(10_000));
    assert!(heap.is_over(10_001));
  }

  #[test]
  fn lists_grow_up_to_a_limit() {
    let mut heap = Heap::new(&[]);
    let list = heap.insert(Object::List(List::default()), 1).unwrap();
    assert_eq!(heap.resize(list, 4), Some(()));
    assert_eq!((heap.list(list).unwrap().capacity, heap.live), (4, 5));
    assert_eq!(heap.resize(list, 1 << 57), None);
    assert_eq!(heap.resize(list, 1 << 56), None);
  }
}
