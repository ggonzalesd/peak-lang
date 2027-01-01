//! A connection that is starting. A name can have several addresses: while one
//! does not answer, it also tries the next one, as browsers do.

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mio::Interest;
use mio::net::TcpStream;
use socket2::{Domain, Protocol, SockRef, Socket, Type};

use crate::reactor::{Reactor, Waits};
use crate::{Answer, Kind, Operation, Options, Problem, Slot, Stream, lock};

/// How long an address has before the next one starts too.
const STAGGER: Duration = Duration::from_millis(250);

struct State {
  /// None once it has an answer.
  operation: Option<Operation>,
  addresses: VecDeque<SocketAddr>,
  attempts: Vec<(u64, TcpStream)>,
  failed: Option<Problem>,
  /// When the next address starts.
  stagger: Option<(Instant, u64)>,
}

pub struct Connecting {
  reactor: &'static Reactor,
  options: Options,
  from: Option<IpAddr>,
  state: Mutex<State>,
}

impl Connecting {
  /// Its time starts now, before its addresses are known.
  pub fn new(
    reactor: &'static Reactor,
    options: Options,
    from: Option<IpAddr>,
    operation: Operation,
  ) -> Arc<Self> {
    let time = operation.due.map(|due| (due, operation.id));
    let connecting = Arc::new(Self {
      reactor,
      options,
      from,
      state: Mutex::new(State {
        operation: Some(operation),
        addresses: VecDeque::new(),
        attempts: Vec::new(),
        failed: None,
        stagger: None,
      }),
    });
    if let Some((due, id)) = time {
      reactor.add_time(due, id, Arc::<Self>::clone(&connecting));
    }
    connecting
  }

  pub fn begin(self: &Arc<Self>, addresses: Result<VecDeque<SocketAddr>, Problem>) {
    let mut state = lock(&self.state);
    match addresses {
      Ok(addresses) => state.addresses = addresses,
      Err(problem) => state.failed = Some(problem),
    }
    self.try_next(&mut state);
  }

  /// Starts with the next address that the system accepts.
  fn try_next(self: &Arc<Self>, state: &mut State) {
    if state.operation.is_none() {
      return;
    }
    self.drop_stagger(state);
    while let Some(address) = state.addresses.pop_front() {
      match self.attempt(address) {
        Ok(attempt) => {
          state.attempts.push(attempt);
          if !state.addresses.is_empty() {
            let (due, id) = (Instant::now() + STAGGER, self.reactor.next_number());
            state.stagger = Some((due, id));
            self.reactor.add_time(due, id, Arc::<Self>::clone(self));
          }
          return;
        }
        Err(problem) => state.failed = Some(problem),
      }
    }
    if state.attempts.is_empty() {
      let problem = state.failed.take().unwrap_or_else(|| Problem::new(Kind::NotFound, "no address"));
      self.finish(state, Err(problem));
    }
  }

  fn attempt(self: &Arc<Self>, address: SocketAddr) -> Result<(u64, TcpStream), Problem> {
    let socket = Socket::new(Domain::for_address(address), Type::STREAM, Some(Protocol::TCP))?;
    socket.set_nonblocking(true)?;
    self.options.apply(&SockRef::from(&socket))?;
    if let Some(from) = self.from {
      socket.bind(&SocketAddr::new(from, 0).into())?;
    }
    if let Err(error) = socket.connect(&address.into())
      && !is_starting(&error)
    {
      return Err(error.into());
    }
    let mut stream = TcpStream::from_std(socket.into());
    let number = self.reactor.next_number();
    let interest = Interest::READABLE | Interest::WRITABLE;
    self.reactor.watch(&mut stream, number, interest, Arc::<Self>::clone(self))?;
    Ok((number, stream))
  }

  fn drop_stagger(&self, state: &mut State) {
    if let Some((due, id)) = state.stagger.take() {
      self.reactor.forget_time(due, id);
    }
  }

  fn finish(&self, state: &mut State, answer: Result<Answer, Problem>) {
    if let Some(operation) = state.operation.take() {
      operation.finish(self.reactor, answer);
    }
    self.clear(state);
  }

  fn clear(&self, state: &mut State) {
    self.drop_stagger(state);
    state.addresses.clear();
    for (number, mut stream) in state.attempts.drain(..) {
      self.reactor.unwatch(&mut stream, number);
    }
  }

  /// Nobody waits for it now. Whether its answer already rang.
  pub fn leave(&self, slot: &Slot) -> bool {
    let mut state = lock(&self.state);
    if let Some(operation) = state.operation.take() {
      operation.discard(self.reactor);
      self.clear(&mut state);
      return false;
    }
    if let Some(Ok(Answer::Stream(Some(stream)))) = slot.take() {
      stream.close();
    }
    true
  }

  fn look(self: &Arc<Self>, number: u64) {
    let mut state = lock(&self.state);
    let Some(index) = state.attempts.iter().position(|attempt| attempt.0 == number) else { return };
    let Some((_, stream)) = state.attempts.get(index) else { return };
    let problem = match stream.take_error() {
      Ok(None) => match stream.peer_addr() {
        Ok(_) => None,
        // It is still starting.
        Err(error) if error.kind() == ErrorKind::NotConnected => return,
        Err(error) => Some(error),
      },
      Ok(Some(error)) | Err(error) => Some(error),
    };
    let (_, mut stream) = state.attempts.swap_remove(index);
    if let Some(problem) = problem {
      self.reactor.unwatch(&mut stream, number);
      state.failed = Some(problem.into());
      return self.try_next(&mut state);
    }
    let connected = Stream::connected(self.reactor, number, stream);
    self.finish(&mut state, connected.map(|stream| Answer::Stream(Some(stream))));
  }
}

impl Waits for Connecting {
  fn ready(self: Arc<Self>, token: u64) {
    self.look(token);
  }

  fn expired(self: Arc<Self>, id: u64) {
    let mut state = lock(&self.state);
    if state.stagger.is_some_and(|(_, stagger)| stagger == id) {
      state.stagger = None;
      return self.try_next(&mut state);
    }
    if state.operation.as_ref().is_some_and(|operation| operation.id == id) {
      self.finish(&mut state, Err(Problem::timed_out()));
    }
  }
}

/// The connection goes on without stopping the thread.
fn is_starting(error: &std::io::Error) -> bool {
  // EINPROGRESS, whose kind is not stable.
  const IN_PROGRESS: i32 = if cfg!(any(target_os = "linux", target_os = "android")) { 115 } else { 36 };
  error.kind() == ErrorKind::WouldBlock || (cfg!(unix) && error.raw_os_error() == Some(IN_PROGRESS))
}
