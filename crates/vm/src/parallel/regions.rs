//! Memory that every thread reads and nobody changes. A region has the objects
//! of one value with all that it contains.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use super::lock;
use crate::heap::Object;

/// The objects of regions have numbers from this one, which are the same in
/// every thread. The ones of a heap stay below it.
pub(crate) const SHARED: u32 = 1 << 31;

/// The numbers that no region uses, as the start and the length of each gap.
pub(crate) struct Numbers(Mutex<BTreeMap<u32, u32>>);

impl Numbers {
  pub fn new() -> Self {
    Self(Mutex::new(BTreeMap::from([(SHARED, u32::MAX - SHARED)])))
  }

  /// The first number of `count` in a row.
  fn take(&self, count: u32) -> Option<u32> {
    let mut gaps = lock(&self.0);
    let (start, length) =
      gaps.iter().find(|&(_, &length)| length >= count).map(|(&start, &length)| (start, length))?;
    gaps.remove(&start);
    if length > count {
      gaps.insert(start + count, length - count);
    }
    Some(start)
  }

  fn give_back(&self, start: u32, count: u32) {
    let mut gaps = lock(&self.0);
    let (mut start, mut count) = (start, count);
    if let Some(next) = gaps.remove(&(start + count)) {
      count += next;
    }
    if let Some((&before, &length)) = gaps.range(..start).next_back()
      && before + length == start
    {
      start = before;
      count += length;
    }
    gaps.insert(start, count);
  }
}

pub(crate) struct Region {
  start: u32,
  objects: Vec<Object>,
  /// The regions that its objects name.
  inside: Vec<Arc<Region>>,
  /// The functions of its objects, and of the regions inside.
  functions: Vec<u32>,
  cost: usize,
  numbers: Arc<Numbers>,
}

impl Region {
  /// Makes a region of `count` objects, which `build` gives once it knows the
  /// number of the first one. None if there are no numbers left.
  pub fn new(
    numbers: &Arc<Numbers>,
    count: usize,
    cost: usize,
    functions: Vec<u32>,
    build: impl FnOnce(u32) -> (Vec<Object>, Vec<Arc<Region>>),
  ) -> Option<Arc<Self>> {
    let start = numbers.take(u32::try_from(count).ok()?)?;
    let (objects, inside) = build(start);
    Some(Arc::new(Self { start, objects, inside, functions, cost, numbers: Arc::clone(numbers) }))
  }

  pub fn functions(&self) -> &[u32] {
    &self.functions
  }
}

impl Drop for Region {
  fn drop(&mut self) {
    // The count was a `u32` when it started.
    self.numbers.give_back(self.start, self.objects.len() as u32);
    // A long chain of regions must not fill the stack.
    let mut left = std::mem::take(&mut self.inside);
    while let Some(region) = left.pop() {
      if let Some(mut region) = Arc::into_inner(region) {
        left.append(&mut region.inside);
      }
    }
  }
}

struct Used {
  region: Arc<Region>,
  marked: bool,
}

/// The regions that a heap names, by their first number, with all the ones
/// inside them.
#[derive(Default)]
pub(crate) struct Regions(BTreeMap<u32, Used>);

impl Regions {
  pub fn object(&self, index: u32) -> Option<&Object> {
    let (&start, used) = self.0.range(..=index).next_back()?;
    used.region.objects.get((index - start) as usize)
  }

  pub fn region_of(&self, index: u32) -> Option<&Arc<Region>> {
    let (_, used) = self.0.range(..=index).next_back()?;
    Some(&used.region)
  }

  /// Returns the cost of what is new.
  pub fn adopt(&mut self, region: &Arc<Region>) -> usize {
    let mut cost = 0;
    let mut left = vec![region];
    while let Some(region) = left.pop() {
      if self.0.contains_key(&region.start) {
        continue;
      }
      self.0.insert(region.start, Used { region: Arc::clone(region), marked: false });
      cost += region.cost;
      left.extend(&region.inside);
    }
    cost
  }

  pub fn mark(&mut self, index: u32) {
    let mut left = match self.0.range_mut(..=index).next_back() {
      Some((_, used)) if !used.marked => {
        used.marked = true;
        vec![Arc::clone(&used.region)]
      }
      _ => return,
    };
    while let Some(region) = left.pop() {
      for inside in &region.inside {
        if let Some(used) = self.0.get_mut(&inside.start)
          && !used.marked
        {
          used.marked = true;
          left.push(Arc::clone(inside));
        }
      }
    }
  }

  /// Forgets the ones without a mark and returns their cost.
  pub fn sweep(&mut self) -> usize {
    let mut freed = 0;
    self.0.retain(|_, used| {
      let keeps = std::mem::take(&mut used.marked);
      if !keeps {
        freed += used.region.cost;
      }
      keeps
    });
    freed
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn text(numbers: &Arc<Numbers>, inside: Vec<Arc<Region>>) -> Arc<Region> {
    Region::new(numbers, 2, 1, vec![], |_| (vec![Object::Text(b"a".as_slice().into()), Object::Free], inside))
      .unwrap()
  }

  #[test]
  fn numbers_are_used_again() {
    let numbers = Arc::new(Numbers::new());
    let (a, b, c) = (text(&numbers, vec![]), text(&numbers, vec![]), text(&numbers, vec![]));
    assert_eq!((a.start, b.start, c.start), (SHARED, SHARED + 2, SHARED + 4));
    drop(a);
    drop(c);
    drop(b);
    assert_eq!(*lock(&numbers.0), BTreeMap::from([(SHARED, u32::MAX - SHARED)]));
  }

  #[test]
  fn a_region_keeps_the_ones_inside() {
    let numbers = Arc::new(Numbers::new());
    let inner = text(&numbers, vec![]);
    let outer = text(&numbers, vec![Arc::clone(&inner)]);
    let mut regions = Regions::default();
    assert_eq!(regions.adopt(&outer), 2);
    assert_eq!(regions.adopt(&inner), 0);
    regions.mark(outer.start + 1);
    assert_eq!(regions.sweep(), 0);
    regions.mark(inner.start);
    assert_eq!(regions.sweep(), 1);
    assert!(regions.object(outer.start).is_none());
    assert!(matches!(regions.object(inner.start), Some(Object::Text(_))));
  }

  #[test]
  fn long_chains_do_not_fill_the_stack() {
    let numbers = Arc::new(Numbers::new());
    let mut last = text(&numbers, vec![]);
    for _ in 0..200_000 {
      last = text(&numbers, vec![last]);
    }
    drop(last);
    assert_eq!(lock(&numbers.0).len(), 1);
  }
}
