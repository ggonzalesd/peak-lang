//! What goes from the memory of a thread to another one. What never changes and
//! is not small moves to a region, and the rest is copied.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;

use super::regions::{Numbers, Region, SHARED};
use crate::heap::{Full, Heap, List, Object};
use crate::op::Code;
use crate::value::{Kind, Value};

/// Copying a text with fewer bytes costs less than sharing it.
const SMALL_TEXT: usize = 256;
/// Looking at so few objects one by one costs less than a table.
const FEW_OBJECTS: usize = 16;
/// The same as a text, for a record or a list with only light values inside.
const SMALL_RECORD: usize = 16;

/// A number of an object is enough as its hash, once its bits are mixed.
#[derive(Default)]
pub(crate) struct Mixed(u64);

impl Hasher for Mixed {
  fn finish(&self) -> u64 {
    self.0
  }

  fn write(&mut self, bytes: &[u8]) {
    for &byte in bytes {
      self.write_u32(byte.into());
    }
  }

  fn write_u32(&mut self, number: u32) {
    self.write_u64(number.into());
  }

  fn write_i64(&mut self, number: i64) {
    self.write_u64(number as u64);
  }

  fn write_u64(&mut self, number: u64) {
    let mixed = (self.0 ^ number).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    self.0 = mixed ^ (mixed >> 32);
  }
}

type Places = HashMap<u32, u32, BuildHasherDefault<Mixed>>;

#[derive(Clone)]
struct Item {
  object: Object,
  cost: usize,
  frozen: bool,
}

/// Its values name its own items by their position after the constants, which
/// have the same numbers in every thread.
#[derive(Clone, Default)]
pub(crate) struct Parcel {
  values: Vec<Value>,
  items: Vec<Item>,
  regions: Vec<Arc<Region>>,
  /// The global constants that its functions use.
  globals: Vec<(u32, Value)>,
}

/// What the values of a machine can name.
pub(crate) struct Names<'a> {
  pub code: &'a Code,
  pub globals: &'a [Value],
  pub numbers: &'a Arc<Numbers>,
}

/// The values of a parcel in their new heap.
pub(crate) struct Unpacked {
  pub values: Vec<Value>,
  pub globals: Vec<(u32, Value)>,
}

/// Why a value cannot cross.
pub(crate) enum Problem {
  /// The checker does not let a task cross.
  Task,
  Full,
}

fn names_object(value: &Value) -> bool {
  matches!(value.kind, Kind::Record | Kind::Text)
}

struct Packer<'h, 'a> {
  heap: &'h mut Heap<'a>,
  names: &'h Names<'h>,
  /// The places of the objects, once they are more than a few.
  places: Places,
  parcel: Parcel,
  known: HashSet<*const Region>,
  /// The objects that the parcel needs, in the order of their places.
  order: Vec<u32>,
  /// The functions whose global variables are not in the parcel yet.
  functions: Vec<u32>,
  seen: HashSet<u32>,
}

impl Parcel {
  /// `runs` is a function that the other thread is going to call.
  pub fn pack(
    heap: &mut Heap<'_>,
    names: &Names<'_>,
    values: &[Value],
    runs: Option<u32>,
  ) -> Result<Self, Problem> {
    let mut packer = Packer {
      heap,
      names,
      places: Places::default(),
      parcel: Self::default(),
      known: HashSet::new(),
      order: Vec::new(),
      functions: runs.into_iter().collect(),
      seen: HashSet::new(),
    };
    packer.parcel.values.reserve_exact(values.len());
    for &value in values {
      let value = packer.translate(value)?;
      packer.parcel.values.push(value);
    }
    // A cell can keep many small parcels.
    packer.parcel.items.reserve_exact(packer.order.len());
    let (mut next, mut given) = (0, HashSet::new());
    loop {
      if let Some(&index) = packer.order.get(next) {
        let item = packer.copy(index)?;
        packer.parcel.items.push(item);
        next += 1;
      } else if let Some(function) = packer.functions.pop() {
        if packer.seen.insert(function) {
          packer.globals_of(function, &mut given)?;
        }
      } else {
        return Ok(packer.parcel);
      }
    }
  }

  /// Puts everything in a heap, which must not collect before someone names
  /// the values.
  pub fn unpack(self, heap: &mut Heap<'_>) -> Result<Unpacked, Full> {
    for region in &self.regions {
      heap.adopt(region);
    }
    let pinned = heap.pinned();
    let mut places = Vec::new();
    places.try_reserve_exact(self.items.len()).map_err(|_| Full)?;
    for item in self.items {
      let index = heap.insert(item.object, item.cost)?;
      if item.frozen {
        heap.freeze(index);
      }
      places.push(index);
    }
    let change = |value: &mut Value| {
      if names_object(value)
        && value.object < SHARED
        && let Some(place) = value.object.checked_sub(pinned)
        && let Some(&index) = places.get(place as usize)
      {
        value.object = index;
      }
    };
    for &index in &places {
      heap.change_values(index, change);
    }
    let mut values = self.values;
    values.iter_mut().for_each(change);
    let mut globals = self.globals;
    globals.iter_mut().map(|(_, value)| value).for_each(change);
    Ok(Unpacked { values, globals })
  }

  /// What the collector of the other heap should count.
  pub fn cost(&self) -> usize {
    self.items.iter().map(|item| item.cost).sum()
  }
}

impl Packer<'_, '_> {
  /// The ones without a value yet are not for a function that already exists.
  fn globals_of(&mut self, function: u32, given: &mut HashSet<u32>) -> Result<(), Problem> {
    for &global in self.names.code.globals_of(function) {
      let value = self.names.globals.get(global as usize).copied().unwrap_or_default();
      if given.insert(global) {
        let value = self.translate(value)?;
        self.parcel.globals.push((global, value));
      }
    }
    Ok(())
  }

  fn uses(&mut self, index: u32) -> Result<(), Problem> {
    let region = self.heap.region_of(index).ok_or(Problem::Full)?;
    if self.known.insert(Arc::as_ptr(region)) {
      self.functions.extend(region.functions());
      self.parcel.regions.push(Arc::clone(region));
    }
    Ok(())
  }

  /// The same value with the number that its object has in the parcel.
  fn translate(&mut self, mut value: Value) -> Result<Value, Problem> {
    self.functions.extend(value.as_function());
    let pinned = self.heap.pinned();
    if !names_object(&value) || value.object < pinned {
      return Ok(value);
    }
    if value.object < SHARED && self.is_shareable(value.object) {
      self.share(value.object)?;
    }
    let index = self.heap.resolved(value.object);
    if index >= SHARED {
      value.object = index;
      self.uses(index)?;
      return Ok(value);
    }
    let place = self.place_of(index);
    value.object = pinned.checked_add(place).filter(|&place| place < SHARED).ok_or(Problem::Full)?;
    Ok(value)
  }

  /// The place of an object in the parcel, which is a new one the first time.
  fn place_of(&mut self, index: u32) -> u32 {
    let next = self.order.len() as u32;
    let known = match self.order.len() > FEW_OBJECTS {
      true => self.places.get(&index).copied(),
      false => self.order.iter().position(|&other| other == index).map(|place| place as u32),
    };
    if let Some(place) = known {
      return place;
    }
    self.order.push(index);
    if self.order.len() > FEW_OBJECTS {
      if self.places.is_empty() {
        self.places.extend(self.order.iter().zip(0..).map(|(&index, place)| (index, place)));
      } else {
        self.places.insert(index, next);
      }
    }
    next
  }

  fn copy(&mut self, index: u32) -> Result<Item, Problem> {
    let (cost, frozen) = (self.heap.cost(index), self.heap.is_frozen(index));
    let mut object = match self.heap.own(index) {
      Some(Object::Text(bytes)) => Object::Text(bytes.clone()),
      Some(Object::Record(fields)) => Object::Record(fields.clone()),
      Some(Object::List(list)) => {
        Object::List(List { items: list.items.clone(), capacity: list.items.len() })
      }
      Some(Object::Cell(cell)) => Object::Cell(Arc::clone(cell)),
      _ => return Err(Problem::Task),
    };
    for value in object.values_mut() {
      *value = self.translate(*value)?;
    }
    Ok(Item { object, cost, frozen })
  }

  fn is_shareable(&self, index: u32) -> bool {
    match self.heap.own(index) {
      Some(Object::Text(bytes)) => bytes.len() >= SMALL_TEXT,
      Some(Object::Record(fields)) if self.heap.is_frozen(index) => {
        fields.len() > SMALL_RECORD || !fields.iter().all(|value| self.is_light(value))
      }
      Some(Object::List(list)) => {
        self.heap.is_frozen(index)
          && (list.items.len() > SMALL_RECORD || !list.items.iter().all(|value| self.is_light(value)))
      }
      _ => false,
    }
  }

  /// It has nothing inside, or a text that costs little to copy.
  fn is_light(&self, value: &Value) -> bool {
    if !names_object(value) || value.object < self.heap.pinned() {
      return true;
    }
    self.heap.text(value.object).is_some_and(|text| text.len() < SMALL_TEXT)
  }

  /// Moves an object that never changes to a region, with all that it has
  /// inside. The heap keeps the way to it.
  fn share(&mut self, root: u32) -> Result<(), Problem> {
    let pinned = self.heap.pinned();
    let mut places = Places::from_iter([(root, 0)]);
    let mut order = vec![root];
    let (mut next, mut cost) = (0, 0usize);
    let mut functions = BTreeSet::new();
    while let Some(&index) = order.get(next) {
      next += 1;
      cost = cost.saturating_add(self.heap.cost(index));
      let values: &[Value] = match self.heap.own(index) {
        Some(Object::Record(fields)) => fields,
        Some(Object::List(list)) => &list.items,
        Some(Object::Text(_) | Object::Cell(_)) => &[],
        _ => return Err(Problem::Task),
      };
      functions.extend(values.iter().filter_map(Value::as_function));
      for value in values.iter().filter(|value| names_object(value)) {
        let index = self.heap.resolved(value.object);
        if index >= SHARED {
          functions.extend(self.heap.region_of(index).into_iter().flat_map(|region| region.functions()));
        }
        if index >= pinned && index < SHARED && !places.contains_key(&index) {
          places.insert(index, order.len() as u32);
          order.push(index);
        }
      }
    }
    let heap = &mut *self.heap;
    let region =
      Region::new(self.names.numbers, order.len(), cost, functions.into_iter().collect(), |start| {
        let mut inside: Vec<Arc<Region>> = Vec::new();
        let mut known = HashSet::new();
        let mut objects = Vec::with_capacity(order.len());
        for &index in &order {
          // Its place is not read again until the region has every object.
          let mut object = heap.take_object(index);
          for value in object.values_mut().iter_mut().filter(|value| names_object(value)) {
            let index = heap.resolved(value.object);
            if let Some(place) = places.get(&index) {
              value.object = start + place;
            } else if index >= SHARED {
              value.object = index;
              if let Some(region) = heap.region_of(index)
                && known.insert(Arc::as_ptr(region))
              {
                inside.push(Arc::clone(region));
              }
            }
          }
          objects.push(object);
        }
        for (place, &index) in order.iter().enumerate() {
          // The region checked that its numbers fit.
          heap.leave_alias(index, start + place as u32);
        }
        (objects, inside)
      });
    self.heap.adopt(&region.ok_or(Problem::Full)?);
    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn text(heap: &mut Heap<'_>, bytes: &[u8]) -> Value {
    Value::text(heap.insert(Object::Text(bytes.into()), 1).unwrap())
  }

  fn record(heap: &mut Heap<'_>, fields: &[Value], frozen: bool) -> Value {
    let index = heap.insert(Object::Record(fields.into()), 1).unwrap();
    if frozen {
      heap.freeze(index);
    }
    Value::record(index)
  }

  fn send(from: &mut Heap<'_>, to: &mut Heap<'_>, value: Value) -> Value {
    let numbers = Arc::new(Numbers::new());
    let names = Names { code: &Code::default(), globals: &[], numbers: &numbers };
    let parcel = Parcel::pack(from, &names, &[value], None).ok().unwrap();
    parcel.unpack(to).unwrap().values[0]
  }

  #[test]
  fn a_copy_keeps_cycles_and_repeated_objects() {
    let (mut from, mut to) = (Heap::new(&[]), Heap::new(&[]));
    let name = text(&mut from, b"name");
    let first = record(&mut from, &[name, name, Value::default()], false);
    from.record_mut(first.object).unwrap()[2] = first;
    text(&mut to, b"other");
    let copy = send(&mut from, &mut to, first);
    let fields = to.record(copy.object).unwrap().to_vec();
    assert_eq!(fields[2].object, copy.object);
    assert_eq!(fields[0].object, fields[1].object);
    assert_eq!(to.text(fields[0].object), Some(&b"name"[..]));
  }

  #[test]
  fn what_never_changes_is_the_same_memory() {
    let (mut from, mut to) = (Heap::new(&[]), Heap::new(&[]));
    let name = text(&mut from, &[b'a'; 1000]);
    let inner = record(&mut from, &[name], true);
    let outer = record(&mut from, &[inner, Value::number(7)], true);
    let holder = record(&mut from, &[outer], false);
    let copy = send(&mut from, &mut to, holder);
    let shared = to.record(copy.object).unwrap()[0];
    assert!(shared.object >= SHARED);
    let path = |heap: &Heap<'_>, outer: u32| {
      let inner = heap.record(outer).unwrap()[0];
      heap.text(heap.record(inner.object).unwrap()[0].object).unwrap().as_ptr()
    };
    assert_eq!(path(&from, outer.object), path(&to, shared.object));
    // The one that made it can go.
    from.sweep();
    to.mark(&[copy]);
    to.sweep();
    drop(from);
    assert_eq!(to.record(shared.object).unwrap()[1].bits, 7);
    to.sweep();
    assert!(to.record(shared.object).is_none());
  }
}
