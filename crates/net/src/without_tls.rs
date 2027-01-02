//! What `session` and `tls` have in a program that encrypts nothing. Nobody can
//! make these values, so the rest of the crate does not change.

use std::io::Error;
use std::sync::Arc;

use mio::net::TcpStream;

use crate::Problem;
use crate::buffer::Buffer;

pub enum ClientConfig {}

pub(crate) enum Received {
  #[expect(dead_code, reason = "only a session gives them")]
  Blocked,
  #[expect(dead_code, reason = "only a session gives them")]
  Something,
  #[expect(dead_code, reason = "only a session gives them")]
  End,
}

pub(crate) enum Session {}

impl Session {
  pub fn client(config: Arc<ClientConfig>, _name: &str) -> Result<Self, Problem> {
    match *config {}
  }

  pub fn is_starting(&self) -> bool {
    match *self {}
  }

  pub fn flush(&mut self, _socket: &mut TcpStream) -> Result<bool, Error> {
    match *self {}
  }

  pub fn write(&mut self, _bytes: &[u8]) -> Result<usize, Error> {
    match *self {}
  }

  pub fn receive(&mut self, _socket: &mut TcpStream, _buffer: &mut Buffer) -> Result<Received, Problem> {
    match *self {}
  }

  pub fn finish(&mut self) {
    match *self {}
  }
}

fn missing() -> Problem {
  Problem::tls("this executable was built without TLS")
}

pub fn check_authority(_pem: &str) -> Result<(), Problem> {
  Err(missing())
}

pub fn client_config(_extra: &[String]) -> Result<Arc<ClientConfig>, Problem> {
  Err(missing())
}
