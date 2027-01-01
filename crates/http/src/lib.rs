//! The messages of HTTP/1.1: reads the head of a request and a body in chunks,
//! and writes responses. It does not know the network.

mod chunks;
mod date;
mod head;
mod response;
#[cfg(test)]
mod tests;

pub use chunks::{chunk, chunked_end, join_chunks};
pub use head::{Body, Head, head_end, read_head};
pub use response::{Content, respond};

/// Why a message is not valid, with the status that answers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid {
  pub status: u16,
  pub message: String,
}

impl Invalid {
  fn new(status: u16, message: impl Into<String>) -> Self {
    Self { status, message: message.into() }
  }

  fn bad(message: impl Into<String>) -> Self {
    Self::new(400, message)
  }
}
