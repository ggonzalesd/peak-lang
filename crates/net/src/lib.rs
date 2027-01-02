//! Sockets that wait without stopping the program.
//!
//! One thread of the process asks the system which sockets can go on. What
//! waits for a socket is inside it, so an operation that leaves, because of its
//! time or a cancellation, loses nothing that arrived.

mod buffer;
mod connect;
mod listener;
mod operation;
mod options;
mod problem;
mod reactor;
#[cfg(feature = "tls")]
mod session;
#[cfg(not(feature = "tls"))]
#[path = "without_tls.rs"]
mod session;
mod state;
mod stream;
#[cfg(test)]
mod tests;
#[cfg(feature = "tls")]
mod tls;

use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

pub use connect::Connecting;
pub use listener::{Binding, Listener};
pub use operation::{Answer, Operation, Ring, Slot, Want};
pub use options::Options;
pub use problem::{Kind, Problem};
pub use reactor::Reactor;
#[cfg(not(feature = "tls"))]
pub use session::{check_authority, client_config};
pub use stream::Stream;
#[cfg(feature = "tls")]
pub use tls::{check_authority, client_config};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An open socket, which every thread can use by its number.
#[derive(Clone)]
pub enum Socket {
  Stream(Arc<Stream>),
  Listener(Arc<Listener>),
}

/// The address, if the text is already one.
pub fn literal(host: &str, port: u16) -> Option<SocketAddr> {
  host.parse::<IpAddr>().ok().map(|ip| SocketAddr::new(ip, port))
}

/// The addresses of a name, in the order of the system. It can take long.
pub fn resolve(host: &str, port: u16) -> Result<VecDeque<SocketAddr>, Problem> {
  let missing = || Problem::new(Kind::NotFound, "the name has no address");
  let found: VecDeque<SocketAddr> = (host, port).to_socket_addrs().map_err(|_| missing())?.collect();
  if found.is_empty() { Err(missing()) } else { Ok(found) }
}

/// Milliseconds of a program, where zero means without a limit.
pub fn time_limit(ms: i64) -> Option<Duration> {
  u64::try_from(ms).ok().filter(|&ms| ms > 0).map(Duration::from_millis)
}
