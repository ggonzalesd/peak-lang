//! The options of a connection.

use std::io::Result;
use std::time::Duration;

use socket2::{SockRef, TcpKeepalive};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
  /// Sends small packets at once.
  pub no_delay: bool,
  /// How long it is silent before asking if the other side is alive.
  pub keep_alive: Option<Duration>,
  /// In bytes. The system decides without them.
  pub receive_buffer: Option<usize>,
  pub send_buffer: Option<usize>,
}

impl Options {
  pub(crate) fn apply(&self, socket: &SockRef<'_>) -> Result<()> {
    socket.set_tcp_nodelay(self.no_delay)?;
    if let Some(time) = self.keep_alive {
      socket.set_tcp_keepalive(&TcpKeepalive::new().with_time(time))?;
    }
    self.apply_buffers(socket)
  }

  /// They go before `listen` and `connect`, which already use them.
  pub(crate) fn apply_buffers(&self, socket: &SockRef<'_>) -> Result<()> {
    if let Some(size) = self.receive_buffer {
      socket.set_recv_buffer_size(size)?;
    }
    if let Some(size) = self.send_buffer {
      socket.set_send_buffer_size(size)?;
    }
    Ok(())
  }
}
