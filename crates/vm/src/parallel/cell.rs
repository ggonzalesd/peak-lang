//! What the threads share and can change: a queue, a table of values by number,
//! some places and a counter. `std/sync` makes its types with them.
//!
//! Who cannot go on waits in a list. Whoever makes room gives it directly what
//! it waits for, so nobody else can take it before.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};

use super::lock;
use super::parcel::Parcel;

/// A task of some machine that waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Waiter {
  pub machine: u64,
  pub ticket: u64,
}

/// What someone waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wish {
  Room,
  Value,
  Key(i64),
  Place,
}

pub(crate) enum Gift {
  /// Whether the queue has the value, or it is closed.
  Sent(bool),
  /// None if the queue is closed and empty.
  Value(Option<Parcel>),
  Key(i64, Option<Parcel>),
  Place,
  /// The time passed first.
  Late,
}

/// Something that another task waited for. The caller has to tell it.
pub(crate) type Notice = (Waiter, Gift);

#[derive(Default)]
struct Slot {
  value: Option<Parcel>,
  held: bool,
  waiting: VecDeque<Waiter>,
}

#[derive(Default)]
struct State {
  queue: VecDeque<Parcel>,
  /// The room of the queue, or the free places.
  limit: usize,
  closed: bool,
  senders: VecDeque<(Waiter, Parcel)>,
  receivers: VecDeque<Waiter>,
  slots: BTreeMap<i64, Slot>,
  entering: VecDeque<Waiter>,
}

#[derive(Default)]
pub(crate) struct Cell {
  number: AtomicI64,
  state: Mutex<State>,
}

impl Cell {
  pub fn with_limit(limit: usize) -> Self {
    Self { state: Mutex::new(State { limit, ..State::default() }), ..Self::default() }
  }

  /// One with a value in the key zero.
  pub fn with_value(value: Parcel) -> Self {
    let slot = Slot { value: Some(value), ..Slot::default() };
    let state = State { slots: BTreeMap::from([(0, slot)]), ..State::default() };
    Self { state: Mutex::new(state), ..Self::default() }
  }

  /// The counter. Loads, exchanges, compares and exchanges, or adds. None if
  /// the sum does not fit.
  pub fn count(&self, operation: i64, first: i64, second: i64) -> Option<i64> {
    let order = Ordering::SeqCst;
    Some(match operation {
      0 => self.number.load(order),
      1 => self.number.swap(first, order),
      2 => self.number.compare_exchange(first, second, order, order).unwrap_or_else(|other| other),
      _ => {
        let add = |number: i64| number.checked_add(first);
        add(self.number.try_update(order, order, add).ok()?)?
      }
    })
  }

  pub fn put(&self, waiter: Waiter, value: Parcel) -> (Option<Gift>, Option<Notice>) {
    let mut state = lock(&self.state);
    if state.closed {
      return (Some(Gift::Sent(false)), None);
    }
    if let Some(receiver) = state.receivers.pop_front() {
      return (Some(Gift::Sent(true)), Some((receiver, Gift::Value(Some(value)))));
    }
    if state.queue.len() < state.limit {
      state.queue.push_back(value);
      return (Some(Gift::Sent(true)), None);
    }
    state.senders.push_back((waiter, value));
    (None, None)
  }

  pub fn take(&self, waiter: Waiter) -> (Option<Gift>, Option<Notice>) {
    let mut state = lock(&self.state);
    if let Some(value) = state.queue.pop_front() {
      let notice = state.senders.pop_front().map(|(sender, value)| {
        state.queue.push_back(value);
        (sender, Gift::Sent(true))
      });
      return (Some(Gift::Value(Some(value))), notice);
    }
    if state.closed {
      return (Some(Gift::Value(None)), None);
    }
    state.receivers.push_back(waiter);
    (None, None)
  }

  pub fn shut(&self) -> Vec<Notice> {
    let mut state = lock(&self.state);
    state.closed = true;
    let senders = std::mem::take(&mut state.senders);
    let receivers = std::mem::take(&mut state.receivers);
    let senders = senders.into_iter().map(|(sender, _)| (sender, Gift::Sent(false)));
    senders.chain(receivers.into_iter().map(|receiver| (receiver, Gift::Value(None)))).collect()
  }

  pub fn hold(&self, waiter: Waiter, key: i64) -> Option<Gift> {
    let mut state = lock(&self.state);
    let slot = state.slots.entry(key).or_default();
    if slot.held {
      slot.waiting.push_back(waiter);
      return None;
    }
    slot.held = true;
    Some(Gift::Key(key, slot.value.clone()))
  }

  /// `change` is the new value, if it is not the same.
  pub fn release(&self, key: i64, change: Option<Option<Parcel>>) -> Option<Notice> {
    let mut state = lock(&self.state);
    let slot = state.slots.get_mut(&key)?;
    if let Some(value) = change {
      slot.value = value;
    }
    if let Some(waiter) = slot.waiting.pop_front() {
      return Some((waiter, Gift::Key(key, slot.value.clone())));
    }
    slot.held = false;
    if slot.value.is_none() {
      state.slots.remove(&key);
    }
    None
  }

  pub fn read(&self, key: i64) -> Option<Parcel> {
    lock(&self.state).slots.get(&key)?.value.clone()
  }

  pub fn values(&self) -> Vec<Parcel> {
    lock(&self.state).slots.values().filter_map(|slot| slot.value.clone()).collect()
  }

  pub fn enter(&self, waiter: Waiter) -> Option<Gift> {
    let mut state = lock(&self.state);
    if state.limit == 0 {
      state.entering.push_back(waiter);
      return None;
    }
    state.limit -= 1;
    Some(Gift::Place)
  }

  pub fn leave(&self) -> Option<Notice> {
    let mut state = lock(&self.state);
    if let Some(waiter) = state.entering.pop_front() {
      return Some((waiter, Gift::Place));
    }
    state.limit = state.limit.saturating_add(1);
    None
  }

  /// Takes out someone who no longer waits. False if it already has its gift,
  /// which is in a message.
  pub fn forget(&self, waiter: Waiter, wish: Wish) -> bool {
    fn take_out(list: &mut VecDeque<Waiter>, waiter: Waiter) -> bool {
      list.iter().position(|other| *other == waiter).and_then(|at| list.remove(at)).is_some()
    }
    let mut state = lock(&self.state);
    match wish {
      Wish::Room => {
        let at = state.senders.iter().position(|(other, _)| *other == waiter);
        at.and_then(|at| state.senders.remove(at)).is_some()
      }
      Wish::Value => take_out(&mut state.receivers, waiter),
      Wish::Key(key) => state.slots.get_mut(&key).is_some_and(|slot| take_out(&mut slot.waiting, waiter)),
      Wish::Place => take_out(&mut state.entering, waiter),
    }
  }

  /// Nobody used the gift, so it goes to the next one.
  pub fn give_back(&self, gift: Gift) -> Option<Notice> {
    match gift {
      Gift::Value(Some(value)) => {
        let mut state = lock(&self.state);
        if let Some(receiver) = state.receivers.pop_front() {
          return Some((receiver, Gift::Value(Some(value))));
        }
        // It was the first one. The queue can have one too many for a while.
        state.queue.push_front(value);
        None
      }
      Gift::Key(key, _) => self.release(key, None),
      Gift::Place => self.leave(),
      Gift::Sent(_) | Gift::Value(None) | Gift::Late => None,
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  const FIRST: Waiter = Waiter { machine: 1, ticket: 1 };
  const SECOND: Waiter = Waiter { machine: 2, ticket: 1 };

  #[test]
  fn a_full_queue_makes_senders_wait_in_order() {
    let cell = Cell::with_limit(1);
    assert!(matches!(cell.put(FIRST, Parcel::default()), (Some(Gift::Sent(true)), None)));
    assert!(matches!(cell.put(FIRST, Parcel::default()), (None, None)));
    assert!(matches!(cell.take(SECOND), (Some(Gift::Value(Some(_))), Some((FIRST, Gift::Sent(true))))));
    assert!(matches!(cell.take(SECOND), (Some(Gift::Value(Some(_))), None)));
    assert!(matches!(cell.take(SECOND), (None, None)));
    assert!(matches!(cell.shut().as_slice(), [(SECOND, Gift::Value(None))]));
    assert!(matches!(cell.put(FIRST, Parcel::default()), (Some(Gift::Sent(false)), None)));
  }

  #[test]
  fn a_value_that_nobody_used_goes_to_the_next_one() {
    let cell = Cell::with_limit(1);
    assert!(cell.take(FIRST).0.is_none());
    assert!(cell.take(SECOND).0.is_none());
    let (_, notice) = cell.put(FIRST, Parcel::default());
    let Some((FIRST, gift)) = notice else { panic!("the first one waited before") };
    assert!(!cell.forget(FIRST, Wish::Value));
    assert!(matches!(cell.give_back(gift), Some((SECOND, Gift::Value(Some(_))))));
  }

  #[test]
  fn one_at_a_time_has_a_key() {
    let cell = Cell::with_value(Parcel::default());
    assert!(matches!(cell.hold(FIRST, 0), Some(Gift::Key(0, Some(_)))));
    assert!(cell.hold(SECOND, 0).is_none());
    assert!(matches!(cell.hold(SECOND, 1), Some(Gift::Key(1, None))));
    assert!(matches!(cell.release(0, Some(None)), Some((SECOND, Gift::Key(0, None)))));
    assert!(cell.release(0, None).is_none());
    assert!(cell.release(1, None).is_none());
    assert!(cell.values().is_empty());
  }

  #[test]
  fn places_and_numbers() {
    let cell = Cell::with_limit(1);
    assert!(cell.enter(FIRST).is_some());
    assert!(cell.enter(SECOND).is_none());
    assert!(matches!(cell.leave(), Some((SECOND, Gift::Place))));
    assert!(cell.leave().is_none());
    assert_eq!(cell.count(3, 5, 0), Some(5));
    assert_eq!(cell.count(2, 5, 7), Some(5));
    assert_eq!(cell.count(3, i64::MAX, 0), None);
    assert_eq!(cell.count(0, 0, 0), Some(7));
  }
}
