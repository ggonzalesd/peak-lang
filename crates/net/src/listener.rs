//! What receives connections.

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use mio::Interest;
use mio::net::{TcpListener, TcpStream};
use socket2::{Domain, Protocol, SockRef, Socket, Type};

use crate::reactor::{Reactor, Waits};
use crate::{Answer, Operation, Options, Problem, Slot, Stream, lock};

#[derive(Clone, Copy, Debug)]
pub struct Binding {
  /// How many connections can wait for an `accept`.
  pub backlog: i32,
  /// Several processes can have the same port.
  pub reuse_port: bool,
  pub only_ipv6: bool,
  /// The ones of its connections.
  pub options: Options,
}

struct State {
  socket: Option<TcpListener>,
  waiting: VecDeque<Operation>,
  /// Connections of a task that left.
  spare: VecDeque<Arc<Stream>>,
}

pub struct Listener {
  reactor: &'static Reactor,
  number: u64,
  pub local: SocketAddr,
  options: Options,
  state: Mutex<State>,
}

impl Listener {
  pub fn open(
    reactor: &'static Reactor,
    address: SocketAddr,
    binding: &Binding,
  ) -> Result<Arc<Self>, Problem> {
    let socket = Socket::new(Domain::for_address(address), Type::STREAM, Some(Protocol::TCP))?;
    // In Windows it would let another program take the port.
    #[cfg(unix)]
    socket.set_reuse_address(true)?;
    #[cfg(unix)]
    if binding.reuse_port {
      socket.set_reuse_port(true)?;
    }
    if address.is_ipv6() {
      socket.set_only_v6(binding.only_ipv6)?;
    }
    binding.options.apply_buffers(&SockRef::from(&socket))?;
    socket.set_nonblocking(true)?;
    socket.bind(&address.into())?;
    socket.listen(binding.backlog)?;
    let socket = TcpListener::from_std(socket.into());
    let listener = Arc::new(Self {
      reactor,
      number: reactor.next_number(),
      local: socket.local_addr()?,
      options: binding.options,
      state: Mutex::new(State { socket: Some(socket), waiting: VecDeque::new(), spare: VecDeque::new() }),
    });
    let waits = Arc::clone(&listener);
    if let Some(socket) = &mut lock(&listener.state).socket {
      reactor.watch(socket, listener.number, Interest::READABLE, waits)?;
    }
    Ok(listener)
  }

  pub fn number(&self) -> u64 {
    self.number
  }

  /// The next connection, or none once it is closed.
  pub fn accept(self: &Arc<Self>, operation: Operation) {
    let mut state = lock(&self.state);
    state.waiting.push_back(operation);
    if state.waiting.len() == 1 {
      self.advance(&mut state);
    }
  }

  fn advance(self: &Arc<Self>, state: &mut State) {
    while !state.waiting.is_empty() {
      let answer = if let Some(stream) = state.spare.pop_front() {
        Ok(Some(stream))
      } else if let Some(socket) = &state.socket {
        match socket.accept() {
          Ok((socket, _)) => {
            // One that already left is not a problem of the program.
            let Ok(stream) = self.prepare(socket) else { continue };
            Ok(Some(stream))
          }
          Err(error) if error.kind() == ErrorKind::WouldBlock => return,
          Err(error) if matches!(error.kind(), ErrorKind::Interrupted | ErrorKind::ConnectionAborted) => {
            continue;
          }
          Err(error) => Err(error.into()),
        }
      } else {
        Ok(None)
      };
      if let Some(operation) = state.waiting.pop_front() {
        operation.finish(self.reactor, answer.map(Answer::Stream));
      }
    }
  }

  fn prepare(&self, socket: TcpStream) -> Result<Arc<Stream>, Problem> {
    self.options.apply(&SockRef::from(&socket))?;
    Stream::accepted(self.reactor, socket)
  }

  /// Nobody waits for this operation now. Whether its answer already rang.
  pub fn leave(self: &Arc<Self>, id: u64, slot: &Slot) -> bool {
    let mut state = lock(&self.state);
    if let Some(index) = state.waiting.iter().position(|operation| operation.id == id) {
      if let Some(operation) = state.waiting.remove(index) {
        operation.discard(self.reactor);
      }
      return false;
    }
    if let Some(Ok(Answer::Stream(Some(stream)))) = slot.take() {
      if state.socket.is_none() {
        stream.close();
      } else {
        state.spare.push_back(stream);
        self.advance(&mut state);
      }
    }
    true
  }

  /// Nobody else can connect. The connections go on.
  pub fn close(self: &Arc<Self>) {
    let mut state = lock(&self.state);
    if let Some(mut socket) = state.socket.take() {
      self.reactor.unwatch(&mut socket, self.number);
    }
    for stream in state.spare.drain(..) {
      stream.close();
    }
    self.advance(&mut state);
  }
}

impl Waits for Listener {
  fn ready(self: Arc<Self>, _token: u64) {
    self.advance(&mut lock(&self.state));
  }

  fn expired(self: Arc<Self>, _id: u64) {}
}
