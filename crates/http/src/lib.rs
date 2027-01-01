//! The messages of HTTP/1.1, for both sides: reads and writes the head of a
//! request or a response, and a body in chunks. It does not know the network.

mod answer;
mod chunks;
mod date;
mod head;
mod request;
mod response;
#[cfg(test)]
mod tests;

pub use answer::{Answer, read_answer};
pub use chunks::{chunk, chunked_end, join_chunks};
pub use head::{Body, Head, head_end, read_head};
pub use request::{Sent, ask};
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
