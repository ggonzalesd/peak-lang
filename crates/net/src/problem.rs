//! Why something failed.

use std::io::{Error, ErrorKind};

/// The numbers that `std/net` reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
  Refused = 1,
  TimedOut = 2,
  Closed = 3,
  NotFound = 4,
  InUse = 5,
  Denied = 6,
  Unreachable = 7,
  TooLong = 8,
  Other = 9,
  Tls = 10,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
  pub kind: Kind,
  pub message: String,
}

impl Problem {
  pub fn new(kind: Kind, message: impl Into<String>) -> Self {
    Self { kind, message: message.into() }
  }

  pub fn closed() -> Self {
    Self::new(Kind::Closed, "the connection is closed")
  }

  pub(crate) fn tls(message: impl Into<String>) -> Self {
    Self::new(Kind::Tls, message)
  }

  #[cfg(feature = "tls")]
  pub(crate) fn cut() -> Self {
    Self::new(Kind::Closed, "the other side left without saying goodbye, so something can be missing")
  }

  pub fn timed_out() -> Self {
    Self::new(Kind::TimedOut, "it took too long")
  }
}

impl From<Error> for Problem {
  fn from(error: Error) -> Self {
    let kind = match error.kind() {
      ErrorKind::ConnectionRefused => Kind::Refused,
      ErrorKind::TimedOut => Kind::TimedOut,
      ErrorKind::ConnectionReset
      | ErrorKind::ConnectionAborted
      | ErrorKind::BrokenPipe
      | ErrorKind::NotConnected => Kind::Closed,
      ErrorKind::AddrInUse => Kind::InUse,
      ErrorKind::PermissionDenied => Kind::Denied,
      ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable | ErrorKind::AddrNotAvailable => {
        Kind::Unreachable
      }
      _ => Kind::Other,
    };
    let text = error.to_string();
    Self::new(kind, text.split(" (os error").next().unwrap_or(&text))
  }
}
