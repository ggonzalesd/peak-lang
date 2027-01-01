//! What a connection has while it is open, and how its bytes move.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{ErrorKind, Read};
use std::sync::Arc;
use std::time::Instant;

use mio::net::TcpStream;

use crate::buffer::Buffer;
use crate::session::{Received, Session};
use crate::{Listener, Operation, Problem, Want};

/// How much one read of the system takes.
pub(crate) const CHUNK: usize = 64 * 1024;

thread_local! {
  static ROOM: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

pub(crate) struct Writing {
  pub operation: Operation,
  pub bytes: Vec<u8>,
  pub sent: usize,
}

/// Who waits for the negotiation of TLS. Until it ends, nothing else moves.
pub(crate) enum Starting {
  Client(Operation),
  Server { due: Instant, id: u64, listener: Arc<Listener> },
}

impl Starting {
  pub fn id(&self) -> u64 {
    match self {
      Self::Client(operation) => operation.id,
      Self::Server { id, .. } => *id,
    }
  }
}

pub(crate) type Started = (Starting, Result<(), Problem>);

pub(crate) struct State {
  /// None once it is closed.
  pub socket: Option<TcpStream>,
  /// Without it nothing is encrypted.
  pub session: Option<Box<Session>>,
  pub starting: Option<Starting>,
  pub buffer: Buffer,
  /// Nothing else arrives.
  pub ended: bool,
  /// What the next read says after what is left.
  pub failed: Option<Problem>,
  pub readers: VecDeque<(Want, Operation)>,
  /// These wait for the end, and take nothing.
  pub watchers: Vec<Operation>,
  pub writers: VecDeque<Writing>,
  /// Say that nothing else will be sent, after the writers.
  pub finishing: bool,
}

pub(crate) fn take_operation(state: &mut State, id: u64) -> Option<Operation> {
  if let Some(index) = state.readers.iter().position(|(_, operation)| operation.id == id) {
    return state.readers.remove(index).map(|(_, operation)| operation);
  }
  if let Some(index) = state.watchers.iter().position(|operation| operation.id == id) {
    return Some(state.watchers.remove(index));
  }
  let index = state.writers.iter().position(|writing| writing.operation.id == id)?;
  state.writers.remove(index).map(|writing| writing.operation)
}

pub(crate) fn fail(state: &mut State, problem: Problem) {
  state.ended = true;
  state.failed = Some(problem);
}

/// Sends what the session has. False if the system takes no more for now.
pub(crate) fn flush(state: &mut State) -> Result<bool, Problem> {
  match (&mut state.socket, &mut state.session) {
    (Some(socket), Some(session)) => Ok(session.flush(socket)?),
    _ => Ok(true),
  }
}

/// Goes on with the negotiation of TLS. It gives who waited for it when it ends.
pub(crate) fn negotiate(state: &mut State) -> Option<Started> {
  state.starting.as_ref()?;
  let result = loop {
    match flush(state) {
      Ok(true) => {}
      Ok(false) => return None,
      Err(problem) => break Err(problem),
    }
    let (Some(socket), Some(session)) = (&mut state.socket, &mut state.session) else {
      break Err(Problem::closed());
    };
    if !session.is_starting() {
      break Ok(());
    }
    match session.receive(socket, &mut state.buffer) {
      Ok(Received::Blocked) => return None,
      Ok(Received::Something) => {}
      // A short client can say all it wants and goodbye at once.
      Ok(Received::End) if session.is_starting() => break Err(Problem::closed()),
      Ok(Received::End) => state.ended = true,
      Err(problem) => break Err(problem),
    }
  };
  if let Err(problem) = &result {
    fail(state, problem.clone());
  }
  state.starting.take().map(|starting| (starting, result))
}

/// As `receive`, for an encrypted connection.
pub(crate) fn receive_secure(state: &mut State) -> bool {
  let (Some(socket), Some(session)) = (&mut state.socket, &mut state.session) else { return false };
  match session.receive(socket, &mut state.buffer) {
    Ok(Received::Blocked) => return false,
    Ok(Received::Something) => {}
    Ok(Received::End) => state.ended = true,
    Err(problem) => fail(state, problem),
  }
  // Some messages need an answer. If it does not fit, the next event sends it.
  let _ = flush(state);
  true
}

/// Whether something changed. If not, the reactor says when to try again.
pub(crate) fn receive(state: &mut State, want: Want) -> bool {
  if state.session.is_some() {
    return receive_secure(state);
  }
  let Some(socket) = &mut state.socket else { return false };
  let most = match want {
    Want::Some(limit) => limit.min(CHUNK),
    _ => CHUNK,
  };
  let read = ROOM.with_borrow_mut(|room| {
    room.resize(CHUNK, 0);
    let count = loop {
      match socket.read(room.get_mut(..most).unwrap_or_default()) {
        Err(error) if error.kind() == ErrorKind::Interrupted => {}
        other => break other,
      }
    }?;
    state.buffer.add(room.get(..count).unwrap_or_default());
    Ok::<usize, std::io::Error>(count)
  });
  match read {
    Ok(0) => state.ended = true,
    Ok(_) => {}
    Err(error) if error.kind() == ErrorKind::WouldBlock => return false,
    Err(error) => {
      state.ended = true;
      state.failed = Some(error.into());
    }
  }
  true
}
