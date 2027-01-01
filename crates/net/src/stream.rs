//! A connection.

use std::collections::VecDeque;
use std::io::{ErrorKind, Write};
use std::net::{Shutdown, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mio::Interest;
use mio::net::TcpStream;
use rustls::{ClientConfig, ServerConfig};
use socket2::SockRef;

use crate::buffer::Buffer;
use crate::reactor::{Reactor, Waits};
use crate::session::{Security, Session};
use crate::state::{
  CHUNK, Started, Starting, State, Writing, fail, flush, negotiate, receive, take_operation,
};
use crate::{Answer, Listener, Operation, Problem, Slot, Want, lock};

/// How long a client of a server has for the negotiation of TLS.
const NEGOTIATION: Duration = Duration::from_secs(10);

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
        session: None,
        starting: None,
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

  /// With TLS, the listener gets it once it is ready.
  pub(crate) fn accepted(
    reactor: &'static Reactor,
    socket: TcpStream,
    security: Option<(Arc<ServerConfig>, Arc<Listener>)>,
  ) -> Result<Arc<Self>, Problem> {
    let number = reactor.next_number();
    let stream = Self::new(reactor, number, socket)?;
    let waits = Arc::clone(&stream);
    let mut state = lock(&stream.state);
    let mut time = None;
    if let Some((config, listener)) = security {
      let (due, id) = (Instant::now() + NEGOTIATION, reactor.next_number());
      state.session = Some(Box::new(Session::server(config)?));
      state.starting = Some(Starting::Server { due, id, listener });
      time = Some((due, id));
    }
    // The first event also starts the negotiation.
    if let Some(socket) = &mut state.socket {
      reactor.watch(socket, number, Interest::READABLE | Interest::WRITABLE, waits)?;
    }
    if let Some((due, id)) = time {
      reactor.add_time(due, id, Arc::<Self>::clone(&stream));
    }
    drop(state);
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

  /// `None` if nothing is encrypted.
  pub fn security(&self) -> Option<Security> {
    lock(&self.state).session.as_ref().map(|session| session.security())
  }

  /// Encrypts everything from now on, if the other side has a certificate for
  /// this name. The answer has this stream.
  pub fn start_tls(
    self: &Arc<Self>,
    config: Result<Arc<ClientConfig>, Problem>,
    name: &str,
    operation: Operation,
  ) {
    let mut state = lock(&self.state);
    self.wait_until(&operation);
    // What arrived before could come from someone in the middle.
    let is_new = state.session.is_none() && state.starting.is_none() && state.buffer.is_empty();
    let session = match config.and_then(|config| Session::client(config, name)) {
      _ if !is_new || !state.readers.is_empty() || !state.writers.is_empty() => {
        Err(Problem::tls("the connection is already in use, so it cannot start to encrypt"))
      }
      session => session,
    };
    match session {
      Ok(session) => state.session = Some(Box::new(session)),
      Err(problem) => return operation.finish(self.reactor, Err(problem)),
    }
    state.starting = Some(Starting::Client(operation));
    let started = negotiate(&mut state);
    drop(state);
    self.tell(started);
  }

  /// The listener has its own lock, so the one of this stream is free.
  fn tell(self: &Arc<Self>, started: Option<Started>) {
    match started {
      None => {}
      Some((Starting::Client(operation), result)) => {
        operation.finish(self.reactor, result.map(|()| Answer::Stream(Some(Arc::clone(self)))));
      }
      Some((Starting::Server { due, id, listener }, result)) => {
        self.reactor.forget_time(due, id);
        listener.negotiated(Arc::clone(self), result.is_ok());
      }
    }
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
    if state.starting.is_some() {
      return;
    }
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
    if state.starting.is_some() {
      return;
    }
    loop {
      let result = match flush(state) {
        Ok(false) => return,
        Ok(true) => None,
        Err(problem) => Some(Err(problem)),
      };
      let Some(writing) = state.writers.front_mut() else { break };
      let rest = writing.bytes.get(writing.sent..).unwrap_or_default();
      let result = match (result, &mut state.socket, &mut state.session) {
        (Some(result), ..) => result,
        (None, None, _) => Err(Problem::closed()),
        (None, Some(_), _) if rest.is_empty() => Ok(Answer::Written),
        (None, Some(socket), session) => {
          let sent = match session {
            Some(session) => session.write(rest),
            None => socket.write(rest),
          };
          match sent {
            Ok(count) => {
              writing.sent += count;
              continue;
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => return,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => Err(error.into()),
          }
        }
      };
      if let Some(writing) = state.writers.pop_front() {
        writing.operation.finish(self.reactor, result);
      }
    }
    if state.finishing {
      if let Some(session) = &mut state.session {
        session.finish();
      }
      // Without room in the system, the next event tries again.
      if !matches!(flush(state), Ok(false))
        && let Some(socket) = &state.socket
      {
        let _ = socket.shutdown(Shutdown::Write);
      }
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
    if let Some(Starting::Client(operation)) =
      state.starting.take_if(|starting| matches!(starting, Starting::Client(found) if found.id == id))
    {
      // Nobody can use a connection that is half encrypted.
      operation.discard(self.reactor);
      fail(state, Problem::closed());
      return true;
    }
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

  pub fn close(self: &Arc<Self>) {
    let mut state = lock(&self.state);
    if state.starting.is_none()
      && let Some(session) = &mut state.session
    {
      session.finish();
      let _ = flush(&mut state);
    }
    if let Some(mut socket) = state.socket.take() {
      self.reactor.unwatch(&mut socket, self.number);
    }
    state.ended = true;
    state.failed = Some(Problem::closed());
    state.buffer = Buffer::default();
    let started = state.starting.take().map(|starting| (starting, Err(Problem::closed())));
    self.advance_reads(&mut state);
    self.advance_writes(&mut state);
    self.look_for_end(&mut state);
    drop(state);
    self.tell(started);
  }
}

impl Waits for Stream {
  fn ready(self: Arc<Self>, _token: u64) {
    let mut state = lock(&self.state);
    if state.starting.is_some() {
      let started = negotiate(&mut state);
      drop(state);
      self.tell(started);
      state = lock(&self.state);
    }
    self.advance_reads(&mut state);
    self.start_time(&mut state);
    if !state.watchers.is_empty() {
      self.look_for_end(&mut state);
    }
    if !state.writers.is_empty() || state.session.is_some() {
      self.advance_writes(&mut state);
    }
  }

  fn expired(self: Arc<Self>, id: u64) {
    let mut state = lock(&self.state);
    if let Some(starting) = state.starting.take_if(|starting| starting.id() == id) {
      fail(&mut state, Problem::timed_out());
      drop(state);
      return self.tell(Some((starting, Err(Problem::timed_out()))));
    }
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
