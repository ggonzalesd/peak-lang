//! What the threads share and can change: a queue, a value, a table of values by
//! number, a list, some places and a counter. `std/sync` makes its types with them.
//!
//! Who cannot go on waits in a list. Whoever makes room gives it directly what
//! it waits for, so nobody else can take it before.

use std::collections::{HashMap, VecDeque};
use std::hash::BuildHasherDefault;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use super::lock;
use super::parcel::{Mixed, Parcel};

/// Looking at so few followers costs nothing.
const FEW_FOLLOWERS: usize = 16;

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
  Hold,
  Place,
}

pub(crate) enum Gift {
  /// Whether the queue has the value, or it is closed.
  Sent(bool),
  /// None if the queue is closed and empty.
  Value(Option<Parcel>),
  Hold(Option<Parcel>),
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

struct Entry {
  /// Copying the parcel does not need the lock.
  value: Arc<Parcel>,
  /// A new number for each change, from 1.
  stamp: i64,
}

enum Entries {
  Table(HashMap<i64, Entry, BuildHasherDefault<Mixed>>),
  List(Vec<Entry>),
}

impl Default for Entries {
  fn default() -> Self {
    Self::Table(HashMap::default())
  }
}

impl Entries {
  fn get(&self, key: i64) -> Option<&Entry> {
    match self {
      Self::Table(table) => table.get(&key),
      Self::List(list) => list.get(usize::try_from(key).ok()?),
    }
  }
}

#[derive(Default)]
struct State {
  queue: VecDeque<Parcel>,
  /// The room of the queue, or the free places.
  limit: usize,
  closed: bool,
  senders: VecDeque<(Waiter, Parcel)>,
  receivers: VecDeque<Waiter>,
  slot: Slot,
  entries: Entries,
  last_stamp: i64,
  /// A table can have several things in one entry.
  length: i64,
  entering: VecDeque<Waiter>,
  /// Nobody is going to take what the queue has.
  broken: bool,
  /// The ones that close if this breaks.
  followers: Vec<Weak<Cell>>,
  /// How many followers there can be before looking for the ones that ended.
  follower_room: usize,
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

  /// One whose entries are a list.
  pub fn with_list() -> Self {
    let state = State { entries: Entries::List(Vec::new()), ..State::default() };
    Self { state: Mutex::new(state), ..Self::default() }
  }

  /// One with a value that only one task at a time can have.
  pub fn with_value(value: Parcel) -> Self {
    let slot = Slot { value: Some(value), ..Slot::default() };
    let state = State { slot, ..State::default() };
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

  /// Never waits: the first value leaves if there is no room. Gives how many
  /// left, or -1 if it is closed.
  pub fn force(&self, value: Parcel) -> (i64, Option<Notice>) {
    let mut state = lock(&self.state);
    if state.closed {
      return (-1, None);
    }
    if let Some(receiver) = state.receivers.pop_front() {
      return (0, Some((receiver, Gift::Value(Some(value)))));
    }
    let old = if state.queue.len() < state.limit { None } else { state.queue.pop_front() };
    state.queue.push_back(value);
    (i64::from(old.is_some()), None)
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

  pub fn is_closed(&self) -> bool {
    lock(&self.state).closed
  }

  /// Whether this one still works, so `follower` closes with it.
  pub fn lead(&self, follower: &Arc<Self>) -> bool {
    let mut state = lock(&self.state);
    if state.broken {
      return false;
    }
    if state.followers.len() >= state.follower_room {
      state.followers.retain(|other| other.upgrade().is_some_and(|other| !other.is_closed()));
      state.follower_room = (state.followers.len() * 2).max(FEW_FOLLOWERS);
    }
    state.followers.push(Arc::downgrade(follower));
    true
  }

  /// The thread that took the values ended. Gives the ones that have to close.
  pub fn break_off(&self) -> Vec<Arc<Self>> {
    let mut state = lock(&self.state);
    state.broken = true;
    let followers = std::mem::take(&mut state.followers);
    let queue = std::mem::take(&mut state.queue);
    drop(state);
    drop(queue);
    followers.iter().filter_map(Weak::upgrade).collect()
  }

  pub fn hold(&self, waiter: Waiter) -> Option<Gift> {
    let slot = &mut lock(&self.state).slot;
    if slot.held {
      slot.waiting.push_back(waiter);
      return None;
    }
    slot.held = true;
    Some(Gift::Hold(slot.value.clone()))
  }

  /// `change` is the new value, if it is not the same.
  pub fn release(&self, change: Option<Parcel>) -> Option<Notice> {
    let slot = &mut lock(&self.state).slot;
    if change.is_some() {
      slot.value = change;
    }
    if let Some(waiter) = slot.waiting.pop_front() {
      return Some((waiter, Gift::Hold(slot.value.clone())));
    }
    slot.held = false;
    None
  }

  pub fn read(&self) -> Option<Parcel> {
    lock(&self.state).slot.value.clone()
  }

  /// A number that is not the same after the entry changes, or 0 without one.
  pub fn stamp(&self, key: i64) -> i64 {
    lock(&self.state).entries.get(key).map_or(0, |entry| entry.stamp)
  }

  pub fn find(&self, key: i64) -> Option<Parcel> {
    let found = lock(&self.state).entries.get(key).map(|entry| Arc::clone(&entry.value));
    found.map(Arc::unwrap_or_clone)
  }

  /// Changes an entry only if it still has its stamp. A list keeps its places,
  /// so nothing can be new or go away in one.
  pub fn swap(&self, key: i64, stamp: i64, value: Option<Parcel>, growth: i64) -> bool {
    let value = value.map(Arc::new);
    let mut state = lock(&self.state);
    let state = &mut *state;
    if state.entries.get(key).map_or(0, |entry| entry.stamp) != stamp {
      return false;
    }
    state.last_stamp += 1;
    let entry = value.map(|value| Entry { value, stamp: state.last_stamp });
    // The old one goes away without the lock.
    let _old = match (&mut state.entries, entry) {
      (Entries::Table(table), Some(entry)) => table.insert(key, entry),
      (Entries::Table(table), None) => table.remove(&key),
      (Entries::List(list), Some(entry)) => {
        let place = usize::try_from(key).ok().and_then(|place| list.get_mut(place));
        let Some(place) = place else { return false };
        Some(std::mem::replace(place, entry))
      }
      (Entries::List(_), None) => return false,
    };
    state.length = state.length.saturating_add(growth);
    true
  }

  /// Adds an entry to a list. False if it is not a list.
  pub fn push(&self, value: Parcel) -> bool {
    let value = Arc::new(value);
    let mut state = lock(&self.state);
    state.last_stamp += 1;
    let stamp = state.last_stamp;
    let Entries::List(list) = &mut state.entries else { return false };
    list.push(Entry { value, stamp });
    state.length += 1;
    true
  }

  pub fn pop(&self) -> Option<Parcel> {
    let mut state = lock(&self.state);
    let Entries::List(list) = &mut state.entries else { return None };
    let entry = list.pop()?;
    state.length -= 1;
    drop(state);
    Some(Arc::unwrap_or_clone(entry.value))
  }

  pub fn length(&self) -> i64 {
    lock(&self.state).length
  }

  pub fn clear(&self) {
    let mut state = lock(&self.state);
    let empty = match state.entries {
      Entries::Table(_) => Entries::default(),
      Entries::List(_) => Entries::List(Vec::new()),
    };
    let old = std::mem::replace(&mut state.entries, empty);
    state.length = 0;
    drop(state);
    drop(old);
  }

  pub fn values(&self) -> Vec<Arc<Parcel>> {
    let state = lock(&self.state);
    let value = |entry: &Entry| Arc::clone(&entry.value);
    match &state.entries {
      Entries::Table(table) => table.values().map(value).collect(),
      Entries::List(list) => list.iter().map(value).collect(),
    }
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
      Wish::Hold => take_out(&mut state.slot.waiting, waiter),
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
      Gift::Hold(_) => self.release(None),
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
  fn a_forced_value_takes_the_place_of_the_first_one() {
    let cell = Cell::with_limit(2);
    let losses: Vec<i64> = (0..4).map(|_| cell.force(Parcel::default()).0).collect();
    assert_eq!(losses, [0, 0, 1, 1]);
    assert!(cell.take(FIRST).0.is_some() && cell.take(FIRST).0.is_some() && cell.take(FIRST).0.is_none());
    assert!(matches!(cell.force(Parcel::default()), (0, Some((FIRST, Gift::Value(Some(_)))))));
    cell.shut();
    assert_eq!(cell.force(Parcel::default()).0, -1);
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
  fn one_at_a_time_has_the_value() {
    let cell = Cell::with_value(Parcel::default());
    assert!(matches!(cell.hold(FIRST), Some(Gift::Hold(Some(_)))));
    assert!(cell.hold(SECOND).is_none());
    assert!(matches!(cell.release(None), Some((SECOND, Gift::Hold(Some(_))))));
    assert!(cell.release(None).is_none());
    assert!(cell.hold(FIRST).is_some());
  }

  #[test]
  fn an_entry_only_changes_from_what_was_read() {
    let cell = Cell::default();
    assert_eq!(cell.stamp(5), 0);
    assert!(cell.swap(5, 0, Some(Parcel::default()), 1));
    let stamp = cell.stamp(5);
    assert!(!cell.swap(5, 0, Some(Parcel::default()), 1));
    assert!(cell.swap(5, stamp, Some(Parcel::default()), 0));
    assert!(!cell.swap(5, stamp, None, -1));
    assert_eq!((cell.length(), cell.values().len()), (1, 1));
    assert!(cell.swap(5, cell.stamp(5), None, -1));
    assert!(cell.find(5).is_none());
    assert_eq!(cell.length(), 0);
  }

  #[test]
  fn a_list_keeps_its_places() {
    let cell = Cell::with_list();
    assert!(cell.pop().is_none());
    assert!(cell.push(Parcel::default()) && cell.push(Parcel::default()));
    assert!(!cell.swap(0, cell.stamp(0), None, 0));
    assert!(!cell.swap(2, 0, Some(Parcel::default()), 0));
    assert!(!cell.swap(-1, 0, Some(Parcel::default()), 0));
    assert!(cell.pop().is_some());
    assert!(cell.find(0).is_some() && cell.find(1).is_none() && cell.find(-1).is_none());
    cell.clear();
    assert_eq!(cell.length(), 0);
  }

  #[test]
  fn the_followers_of_a_broken_queue_close() {
    let (leader, first, last) =
      (Cell::with_limit(1), Arc::new(Cell::with_limit(1)), Arc::new(Cell::with_limit(1)));
    assert!(leader.lead(&first));
    for _ in 0..100 {
      let ended = Arc::new(Cell::with_limit(1));
      assert!(leader.lead(&ended));
      ended.shut();
    }
    assert!(lock(&leader.state).followers.len() <= FEW_FOLLOWERS);
    let found = leader.break_off();
    assert!(found.iter().any(|other| Arc::ptr_eq(other, &first)));
    assert!(!leader.lead(&last));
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
