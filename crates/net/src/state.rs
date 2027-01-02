//! What a connection has while it is open, and how its bytes move.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{ErrorKind, Read};

use mio::net::TcpStream;

use crate::buffer::Buffer;
use crate::{Operation, Problem, Want};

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

pub(crate) struct State {
  /// None once it is closed.
  pub socket: Option<TcpStream>,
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

/// Whether something changed. If not, the reactor says when to try again.
pub(crate) fn receive(state: &mut State, want: Want) -> bool {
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
