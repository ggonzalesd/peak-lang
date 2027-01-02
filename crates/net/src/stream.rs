//! A connection.

use std::collections::VecDeque;
use std::io::{ErrorKind, Write};
use std::net::{Shutdown, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mio::Interest;
use mio::net::TcpStream;
use socket2::SockRef;

use crate::buffer::Buffer;
use crate::reactor::{Reactor, Waits};
use crate::state::{CHUNK, State, Writing, receive, take_operation};
use crate::{Answer, Operation, Problem, Slot, Want, lock};

pub struct Stream {
  reactor: &'static Reactor,
  number: u64,
  pub local: SocketAddr,
  pub remote: SocketAddr,
  state: Mutex<State>,
}

impl Stream {
  fn new(reactor: &'static Reactor, number: u64, socket: TcpStream) -> Result<Arc<Self>, Problem> {
    Ok(Arc::new(Self {
      reactor,
      number,
      local: socket.local_addr()?,
      remote: socket.peer_addr()?,
      state: Mutex::new(State {
        socket: Some(socket),
        buffer: Buffer::default(),
        ended: false,
        failed: None,
        readers: VecDeque::new(),
        watchers: Vec::new(),
        writers: VecDeque::new(),
        finishing: false,
      }),
    }))
  }

  pub(crate) fn accepted(reactor: &'static Reactor, socket: TcpStream) -> Result<Arc<Self>, Problem> {
    let number = reactor.next_number();
    let stream = Self::new(reactor, number, socket)?;
    let waits = Arc::clone(&stream);
    if let Some(socket) = &mut lock(&stream.state).socket {
      reactor.watch(socket, number, Interest::READABLE | Interest::WRITABLE, waits)?;
    }
    Ok(stream)
  }

  /// One that the reactor already watches with this number.
  pub(crate) fn connected(
    reactor: &'static Reactor,
    number: u64,
    socket: TcpStream,
  ) -> Result<Arc<Self>, Problem> {
    let stream = Self::new(reactor, number, socket)?;
    reactor.hand_over(number, Arc::<Self>::clone(&stream));
    Ok(stream)
  }

  pub fn number(&self) -> u64 {
    self.number
  }

  pub fn read(self: &Arc<Self>, want: Want, operation: Operation) {
    let mut state = lock(&self.state);
    self.wait_until(&operation);
    state.readers.push_back((want, operation));
    if state.readers.len() == 1 {
      self.advance_reads(&mut state);
      self.start_time(&mut state);
    }
  }

  /// Answers when the other side leaves. What arrives before stays for the
  /// reads.
  pub fn watch_end(&self, operation: Operation) {
    let mut state = lock(&self.state);
    state.watchers.push(operation);
    self.look_for_end(&mut state);
  }

  /// Whether the other side left, as far as the system knows.
  pub fn has_ended(&self) -> bool {
    let mut state = lock(&self.state);
    self.look_for_end(&mut state);
    state.ended
  }

  /// Nothing arrived that nobody has read.
  pub fn is_empty(&self) -> bool {
    lock(&self.state).buffer.is_empty()
  }

  /// It is open, and nothing arrived that nobody asked for.
  pub fn is_quiet(&self) -> bool {
    let mut state = lock(&self.state);
    self.look_for_end(&mut state);
    !state.ended && state.buffer.is_empty()
  }

  /// Reads ahead, but not without a limit: the other side could send more and
  /// more. A read does it if there is one.
  fn look_for_end(&self, state: &mut State) {
    while state.readers.is_empty() && !state.ended && state.buffer.len() < CHUNK {
      if !receive(state, Want::Some(CHUNK)) {
        break;
      }
    }
    if state.ended {
      for operation in std::mem::take(&mut state.watchers) {
        operation.finish(self.reactor, Ok(Answer::Bytes(Vec::new())));
      }
    }
  }

  /// A frame that began has its own time.
  fn start_time(self: &Arc<Self>, state: &mut State) {
    if state.buffer.is_empty() {
      return;
    }
    if let Some((Want::Frame { then, .. }, operation)) = state.readers.front_mut()
      && let Some(time) = then.take()
    {
      let due = Instant::now() + time;
      if let Some(before) = operation.due.replace(due) {
        self.reactor.forget_time(before, operation.id);
      }
      self.reactor.add_time(due, operation.id, Arc::<Self>::clone(self));
    }
  }

  pub fn write(self: &Arc<Self>, bytes: Vec<u8>, operation: Operation) {
    let mut state = lock(&self.state);
    self.wait_until(&operation);
    if state.finishing {
      return operation.finish(self.reactor, Err(Problem::closed()));
    }
    state.writers.push_back(Writing { operation, bytes, sent: 0 });
    if state.writers.len() == 1 {
      self.advance_writes(&mut state);
    }
  }

  /// With the state locked, so the time cannot end before the operation is in it.
  fn wait_until(self: &Arc<Self>, operation: &Operation) {
    if let Some(due) = operation.due {
      self.reactor.add_time(due, operation.id, Arc::<Self>::clone(self));
    }
  }

  fn advance_reads(&self, state: &mut State) {
    while let Some(&(want, _)) = state.readers.front() {
      let answer = match state.buffer.answer(want, state.ended) {
        // After what arrived goes the reason of the end.
        Some(Ok(bytes)) if bytes.is_empty() && state.failed.is_some() => state.failed.clone().map(Err),
        // Half of a text is not the text.
        Some(Ok(_)) if matches!(want, Want::Rest(_)) && state.failed.is_some() => {
          state.failed.clone().map(Err)
        }
        Some(Err(_)) if state.failed.is_some() => state.failed.clone().map(Err),
        answer => answer,
      };
      if let Some(answer) = answer {
        if let Some((_, operation)) = state.readers.pop_front() {
          operation.finish(self.reactor, answer.map(Answer::Bytes));
        }
      } else if !receive(state, want) {
        return;
      }
    }
  }

  fn advance_writes(&self, state: &mut State) {
    while let Some(writing) = state.writers.front_mut() {
      let rest = writing.bytes.get(writing.sent..).unwrap_or_default();
      let result = match &mut state.socket {
        None => Err(Problem::closed()),
        Some(_) if rest.is_empty() => Ok(Answer::Written),
        Some(socket) => match socket.write(rest) {
          Ok(count) => {
            writing.sent += count;
            continue;
          }
          Err(error) if error.kind() == ErrorKind::WouldBlock => return,
          Err(error) if error.kind() == ErrorKind::Interrupted => continue,
          Err(error) => Err(error.into()),
        },
      };
      if let Some(writing) = state.writers.pop_front() {
        writing.operation.finish(self.reactor, result);
      }
    }
    if state.finishing
      && let Some(socket) = &state.socket
    {
      let _ = socket.shutdown(Shutdown::Write);
    }
  }

  /// Nobody waits for this operation now. Whether its answer already rang.
  pub fn leave(&self, id: u64, slot: &Slot) -> bool {
    let mut state = lock(&self.state);
    if self.remove(&mut state, id) {
      return false;
    }
    if let Some(Ok(Answer::Bytes(bytes))) = slot.take() {
      state.buffer.give_back(bytes);
    }
    true
  }

  fn remove(&self, state: &mut State, id: u64) -> bool {
    let Some(operation) = take_operation(state, id) else { return false };
    operation.discard(self.reactor);
    true
  }

  /// Nothing else will be sent, and the other side knows it.
  pub fn finish(&self) {
    let mut state = lock(&self.state);
    if !std::mem::replace(&mut state.finishing, true) && state.writers.is_empty() {
      self.advance_writes(&mut state);
    }
  }

  /// The next close cuts the connection, without sending what is left.
  pub fn cut(&self) {
    if let Some(socket) = &lock(&self.state).socket {
      let _ = SockRef::from(socket).set_linger(Some(Duration::ZERO));
    }
  }

  pub fn close(&self) {
    let mut state = lock(&self.state);
    if let Some(mut socket) = state.socket.take() {
      self.reactor.unwatch(&mut socket, self.number);
    }
    state.ended = true;
    state.failed = Some(Problem::closed());
    state.buffer = Buffer::default();
    self.advance_reads(&mut state);
    self.advance_writes(&mut state);
    self.look_for_end(&mut state);
  }
}

impl Waits for Stream {
  fn ready(self: Arc<Self>, _token: u64) {
    let mut state = lock(&self.state);
    self.advance_reads(&mut state);
    self.start_time(&mut state);
    if !state.watchers.is_empty() {
      self.look_for_end(&mut state);
    }
    if !state.writers.is_empty() {
      self.advance_writes(&mut state);
    }
  }

  fn expired(self: Arc<Self>, id: u64) {
    let mut state = lock(&self.state);
    // Its time could change while this one was on its way.
    let later =
      |operation: &Operation| operation.id == id && operation.due.is_some_and(|due| due > Instant::now());
    if state.readers.iter().any(|(_, operation)| later(operation)) {
      return;
    }
    let operation = take_operation(&mut state, id);
    drop(state);
    if let Some(operation) = operation {
      operation.finish(self.reactor, Err(Problem::timed_out()));
    }
  }
}
