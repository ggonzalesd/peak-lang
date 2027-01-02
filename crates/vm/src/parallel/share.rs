//! How the tasks of a machine use the shared cells, and wait for them.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::sync::Arc;

use peak_bytecode::program::{FAILURE_TAG, SUCCESS_TAG};

use super::cell::{Cell, Gift, Notice, Waiter, Wish};
use super::launch::lost;
use super::parcel::Parcel;
use crate::heap::{Heap, List, Object};
use crate::machine::{Machine, Run, State, Task, fail, internal};
use crate::op::CellStep;
use crate::value::Value;

/// What a task asked of a cell.
pub(crate) struct Claim {
  cell: Arc<Cell>,
  wish: Wish,
  ticket: u64,
  /// The milliseconds that it waits.
  limit: Option<i64>,
  /// What it got, until its turn comes.
  gift: Option<Gift>,
}

/// What the machine has to give back if it stops: a place, or the value.
struct Hold {
  cell: Arc<Cell>,
  is_place: bool,
}

/// The waits of a machine.
#[derive(Default)]
pub(crate) struct Claims {
  last: u64,
  /// The task of each ticket.
  tasks: HashMap<u64, u32>,
  /// The time and the ticket.
  limits: BinaryHeap<Reverse<(u64, u64)>>,
  holds: Vec<Hold>,
  /// The queues that break if the machine ends.
  owned: Vec<Arc<Cell>>,
}

impl Claims {
  pub fn is_empty(&self) -> bool {
    self.tasks.is_empty()
  }

  /// The next time that a claim ends.
  fn next_time(&mut self) -> Option<u64> {
    while let Some(Reverse((time, ticket))) = self.limits.peek() {
      if self.tasks.contains_key(ticket) {
        return Some(*time);
      }
      self.limits.pop();
    }
    None
  }

  /// How many things the machine has to give back.
  pub fn held(&self) -> usize {
    self.holds.len()
  }
}

impl Machine<'_> {
  pub(crate) fn cell_step(&mut self, step: CellStep) -> Run {
    match step {
      CellStep::Queue => {
        let limit = self.pop()?.bits;
        let valid = usize::try_from(limit).ok().filter(|&limit| limit > 0);
        let limit =
          valid.ok_or_else(|| fail(&format!("The limit has to be at least 1, and this is {limit}")))?;
        self.new_cell(Cell::with_limit(limit))
      }
      CellStep::Keep => {
        let parcel = self.pop_parcel()?;
        self.new_cell(Cell::with_value(parcel))
      }
      CellStep::Put => self.claim(Wish::Room, None),
      CellStep::Take { limited } => {
        let limit = if limited { Some(self.pop()?.bits) } else { None };
        self.claim(Wish::Value, limit)
      }
      CellStep::Hold => self.claim(Wish::Hold, None),
      CellStep::Enter => self.claim(Wish::Place, None),
      CellStep::Shut => {
        let cell = self.pop_cell()?;
        self.shut(&cell)?;
        self.push(Value::default());
        Ok(())
      }
      CellStep::Release => {
        let parcel = self.pop_parcel()?;
        let cell = self.pop_cell()?;
        self.drop_hold(&cell, false)?;
        self.give(&cell, cell.release(Some(parcel)))?;
        self.push(Value::default());
        Ok(())
      }
      CellStep::Leave => {
        let cell = self.pop_cell()?;
        self.drop_hold(&cell, true)?;
        self.give(&cell, cell.leave())?;
        self.push(Value::default());
        Ok(())
      }
      CellStep::Read => {
        let parcel = self.pop_cell()?.read();
        self.push_parcel(parcel)
      }
      CellStep::Values => self.cell_values(),
      CellStep::Count => {
        let (second, first, operation) = (self.pop()?.bits, self.pop()?.bits, self.pop()?.bits);
        let found = self.pop_cell()?.count(operation, first, second);
        self.push(Value::number(found.ok_or_else(|| fail("Integer overflow"))?));
        Ok(())
      }
      CellStep::Own => {
        let cell = self.pop_cell()?;
        let owned = &mut self.link()?.claims.owned;
        // A closed one still has to answer until nobody else knows it.
        owned.retain(|cell| !cell.is_closed() || Arc::strong_count(cell) > 1);
        owned.push(cell);
        self.push(Value::default());
        Ok(())
      }
      CellStep::Force => {
        let parcel = self.pop_parcel()?;
        let cell = self.pop_cell()?;
        let (lost, notice) = cell.force(parcel);
        self.give(&cell, notice)?;
        self.push(Value::number(lost));
        Ok(())
      }
      CellStep::Follow => {
        let (leader, cell) = (self.pop_cell()?, self.pop_cell()?);
        if !leader.lead(&cell) {
          self.shut(&cell)?;
        }
        self.push(Value::default());
        Ok(())
      }
      _ => self.entry_step(step),
    }
  }

  fn shut(&mut self, cell: &Arc<Cell>) -> Run {
    for notice in cell.shut() {
      self.give(cell, Some(notice))?;
    }
    Ok(())
  }

  /// The steps of the tables and the lists, where nobody waits.
  fn entry_step(&mut self, step: CellStep) -> Run {
    match step {
      CellStep::List => self.new_cell(Cell::with_list()),
      CellStep::Table => self.new_cell(Cell::default()),
      CellStep::Stamp => {
        let key = self.pop()?.bits;
        let stamp = self.pop_cell()?.stamp(key);
        self.push(Value::number(stamp));
        Ok(())
      }
      CellStep::Find => {
        let key = self.pop()?.bits;
        let parcel = self.pop_cell()?.find(key);
        self.push_parcel(parcel)
      }
      CellStep::Swap => {
        let (growth, value) = (self.pop()?.bits, self.pop()?);
        let is_some = u32::from(value.unwrapped().0) == SUCCESS_TAG;
        let parcel = if is_some { Some(self.pack(&[value], None)?) } else { None };
        let (stamp, key) = (self.pop()?.bits, self.pop()?.bits);
        let done = self.pop_cell()?.swap(key, stamp, parcel, growth);
        self.push(Value::boolean(done));
        Ok(())
      }
      CellStep::Push => {
        let parcel = self.pop_parcel()?;
        if !self.pop_cell()?.push(parcel) {
          return Err(internal("not a shared list"));
        }
        self.push(Value::default());
        Ok(())
      }
      CellStep::Pop => {
        let parcel = self.pop_cell()?.pop();
        self.push_parcel(parcel)
      }
      CellStep::Length => {
        let length = self.pop_cell()?.length();
        self.push(Value::number(length));
        Ok(())
      }
      CellStep::Clear => {
        self.pop_cell()?.clear();
        self.push(Value::default());
        Ok(())
      }
      _ => Err(internal("not a step of an entry")),
    }
  }

  fn new_cell(&mut self, cell: Cell) -> Run {
    let object = self.allocate(Object::Cell(Arc::new(cell)), Heap::record_cost(1))?;
    self.push(Value::record(object));
    Ok(())
  }

  fn pop_cell(&mut self) -> Run<Arc<Cell>> {
    let value = self.pop()?;
    self.heap.cell(value.object).cloned().ok_or_else(|| internal("not a shared value"))
  }

  /// What a cell keeps is in a `Some`, which is how it is given.
  fn pop_parcel(&mut self) -> Run<Parcel> {
    let value = self.pop()?.wrapped(SUCCESS_TAG as u8);
    self.pack(&[value], None)
  }

  /// Pushes an `Option`.
  fn push_parcel(&mut self, parcel: Option<Parcel>) -> Run {
    let Some(parcel) = parcel else {
      self.push(Value::none());
      return Ok(());
    };
    if self.heap.is_over(parcel.cost()) {
      self.collect();
    }
    let values = self.unpack(parcel)?;
    self.push(values.first().copied().unwrap_or_default());
    Ok(())
  }

  /// A list with the values of all the entries.
  fn cell_values(&mut self) -> Run {
    let parcels = self.pop_cell()?.values();
    let list = self.allocate(Object::List(List::default()), Heap::record_cost(0))?;
    self.push(Value::record(list));
    self.reserve_items(list, parcels.len())?;
    for parcel in parcels {
      self.push_parcel(Some(Arc::unwrap_or_clone(parcel)))?;
      let value = self.pop()?.unwrapped().1;
      let items = self.heap.list_mut(list).ok_or_else(|| internal("a lost list"))?;
      items.items.push(value);
    }
    Ok(())
  }

  /// Asks for something, and waits if it has to. The cell is on the stack, below
  /// the value of `Room`.
  fn claim(&mut self, wish: Wish, limit: Option<i64>) -> Run {
    if self.must_leave() || self.starter_leaves() {
      return self.leave();
    }
    let parcel = if wish == Wish::Room { Some(self.pop_parcel()?) } else { None };
    let cell = self.pop_cell()?;
    let machine = self.number();
    let claims = &mut self.link()?.claims;
    claims.last += 1;
    let waiter = Waiter { machine, ticket: claims.last };
    let (gift, notice) = match (wish, parcel) {
      (Wish::Room, Some(parcel)) => cell.put(waiter, parcel),
      (Wish::Hold, _) => (cell.hold(waiter), None),
      (Wish::Place, _) => (cell.enter(waiter), None),
      _ => cell.take(waiter),
    };
    let waits = gift.is_none();
    self.give(&cell, notice)?;
    self.task.claim = Some(Box::new(Claim { cell, wish, ticket: waiter.ticket, limit, gift }));
    if !waits {
      self.arrive();
      return self.accept();
    }
    let due = limit.map(|limit| {
      let time = u64::try_from(limit).unwrap_or(0).saturating_mul(1000);
      self.tasks.clock.now().saturating_add(time)
    });
    let id = self.park(Task::default())?;
    let claims = &mut self.link()?.claims;
    claims.tasks.insert(waiter.ticket, id);
    claims.limits.extend(due.map(|due| Reverse((due, waiter.ticket))));
    self.next_task()
  }

  /// Whether who called this leaves at its next `.await`, which is the one of
  /// this task. Then nobody would have what it takes.
  fn starter_leaves(&self) -> bool {
    self.tasks.callers.iter().any(|&id| {
      let task = self.tasks.parked.get(id as usize).and_then(Option::as_ref);
      task.is_some_and(|task| task.state == State::Leaving && !task.held)
    })
  }

  /// The current task has its turn, and takes what it got.
  pub(crate) fn accept(&mut self) -> Run {
    let Some(claim) = self.task.claim.take() else { return Ok(()) };
    let Claim { cell, limit, gift, .. } = *claim;
    match gift.ok_or_else(|| internal("a claim without an answer"))? {
      Gift::Sent(sent) => self.push(Value::boolean(sent)),
      Gift::Late => {
        self.push(Value::number(limit.unwrap_or(0)).wrapped(FAILURE_TAG as u8));
      }
      Gift::Place => {
        self.link()?.claims.holds.push(Hold { cell, is_place: true });
        self.push(Value::default());
      }
      Gift::Hold(parcel) => {
        self.link()?.claims.holds.push(Hold { cell, is_place: false });
        self.push_parcel(parcel)?;
      }
      Gift::Value(parcel) => {
        self.push_parcel(parcel)?;
        if limit.is_some() {
          let value = self.pop()?.wrapped(SUCCESS_TAG as u8);
          self.push(value);
        }
      }
    }
    Ok(())
  }

  fn drop_hold(&mut self, cell: &Arc<Cell>, is_place: bool) -> Run {
    let holds = &mut self.link()?.claims.holds;
    let found = holds.iter().rposition(|hold| hold.is_place == is_place && Arc::ptr_eq(&hold.cell, cell));
    holds.remove(found.ok_or_else(|| internal("it gives back what it does not have"))?);
    Ok(())
  }

  fn give(&mut self, cell: &Arc<Cell>, notice: Option<Notice>) -> Run {
    let machine = self.number();
    match notice {
      // Without a message, so what comes next already sees it.
      Some((waiter, gift)) if waiter.machine == machine => self.receive_gift(waiter.ticket, cell, gift),
      _ => {
        self.link()?.runtime.give(cell, notice);
        Ok(())
      }
    }
  }

  /// A claim has its answer. Its task may have left before.
  pub(crate) fn receive_gift(&mut self, ticket: u64, cell: &Arc<Cell>, gift: Gift) -> Run {
    let Some(id) = self.link()?.claims.tasks.remove(&ticket) else {
      return self.give(cell, cell.give_back(gift));
    };
    self.arrives(id, gift)
  }

  fn arrives(&mut self, id: u32, gift: Gift) -> Run {
    let task = self.tasks.slot(id)?.as_mut().ok_or_else(lost)?;
    task.claim.as_mut().ok_or_else(lost)?.gift = Some(gift);
    self.tasks.ready.push_back(id);
    Ok(())
  }

  /// The task of a claim leaves. Whether it was in the queue of the ones that
  /// can go on.
  pub(crate) fn give_up(&mut self, claim: Claim) -> Run<bool> {
    let machine = self.number();
    let Claim { cell, wish, ticket, gift, .. } = claim;
    if let Some(gift) = gift {
      self.give(&cell, cell.give_back(gift))?;
      return Ok(true);
    }
    self.link()?.claims.tasks.remove(&ticket);
    // If it is not there, a message brings the gift.
    cell.forget(Waiter { machine, ticket }, wish);
    Ok(false)
  }

  /// The claims whose time has come.
  pub(crate) fn expire(&mut self) -> Run {
    let (now, machine) = (self.tasks.clock.now(), self.number());
    loop {
      let claims = &mut self.link()?.claims;
      let Some(&Reverse((due, ticket))) = claims.limits.peek() else { return Ok(()) };
      if due > now {
        return Ok(());
      }
      claims.limits.pop();
      let Some(&id) = claims.tasks.get(&ticket) else { continue };
      let claim = self.tasks.slot(id)?.as_ref().and_then(|task| task.claim.as_ref()).ok_or_else(lost)?;
      if claim.cell.forget(Waiter { machine, ticket }, claim.wish) {
        self.link()?.claims.tasks.remove(&ticket);
        self.arrives(id, Gift::Late)?;
      }
    }
  }

  /// The next time that something waits for.
  pub(crate) fn next_due(&mut self) -> Option<u64> {
    let claim = self.link.as_mut().and_then(|link| link.claims.next_time());
    self.tasks.next_time().into_iter().chain(claim).min()
  }

  /// Gives back what the machine took after the first `count` things, because
  /// it stopped and nobody closes them. The values are the last kept ones.
  pub(crate) fn drop_holds(&mut self, count: usize) {
    let Some(link) = self.link.as_deref_mut() else { return };
    let count = count.min(link.claims.holds.len());
    for Hold { cell, is_place } in link.claims.holds.split_off(count) {
      let notice = if is_place { cell.leave() } else { cell.release(None) };
      link.runtime.give(&cell, notice);
    }
  }

  /// Nothing more runs here, so others can have what its tasks waited for.
  pub(crate) fn let_go(&mut self) {
    self.drop_claims();
    self.drop_holds(0);
    self.break_owned();
  }

  /// Nobody here answers any more, and the others have to know it.
  pub(crate) fn break_owned(&mut self) {
    let Some(link) = self.link.as_deref_mut() else { return };
    for cell in std::mem::take(&mut link.claims.owned) {
      for other in std::iter::once(Arc::clone(&cell)).chain(cell.break_off()) {
        for notice in other.shut() {
          link.runtime.give(&other, Some(notice));
        }
      }
    }
  }

  /// Every parked task leaves what it asked for.
  pub(crate) fn drop_claims(&mut self) {
    let (answered, waiting): (Vec<Claim>, Vec<Claim>) =
      self.tasks.take_claims().into_iter().partition(|claim| claim.gift.is_some());
    // What an answered one gives back must not go to one of these.
    for claim in waiting.into_iter().chain(answered) {
      let _ = self.give_up(claim);
    }
  }
}
