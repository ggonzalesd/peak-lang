//! What an encrypted connection has between the socket and its bytes.

use std::io::{Error, ErrorKind, IoSlice, Read, Write};
use std::sync::Arc;

use mio::net::TcpStream;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, Connection, ProtocolVersion, ServerConfig, ServerConnection};

use crate::Problem;
use crate::buffer::Buffer;

pub(crate) enum Received {
  /// The system says when there is more.
  Blocked,
  Something,
  End,
}

/// What a program can know of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Security {
  /// 12 or 13.
  pub version: u8,
  /// The name that the client asked for.
  pub name: String,
}

/// Joins the pieces in one `write`. With the `write_vectored` of a socket, the
/// system ends the whole process if the other side already left.
struct Whole<'a>(&'a mut TcpStream);

impl Write for Whole<'_> {
  fn write(&mut self, bytes: &[u8]) -> Result<usize, Error> {
    self.0.write(bytes)
  }

  fn write_vectored(&mut self, pieces: &[IoSlice<'_>]) -> Result<usize, Error> {
    match pieces {
      [one] => self.0.write(one),
      _ => self.0.write(&pieces.iter().flat_map(|piece| piece.iter().copied()).collect::<Vec<u8>>()),
    }
  }

  fn flush(&mut self) -> Result<(), Error> {
    self.0.flush()
  }
}

pub(crate) struct Session {
  connection: Connection,
  name: String,
}

impl Session {
  pub fn client(config: Arc<ClientConfig>, name: &str) -> Result<Self, Problem> {
    let server = ServerName::try_from(name.to_owned());
    let server = server.map_err(|_| Problem::tls("this is not the name of a server"))?;
    let connection = ClientConnection::new(config, server)?.into();
    Ok(Self { connection, name: name.to_owned() })
  }

  pub fn server(config: Arc<ServerConfig>) -> Result<Self, Problem> {
    Ok(Self { connection: ServerConnection::new(config)?.into(), name: String::new() })
  }

  pub fn is_starting(&self) -> bool {
    self.connection.is_handshaking()
  }

  pub fn security(&self) -> Security {
    let version = if self.connection.protocol_version() == Some(ProtocolVersion::TLSv1_3) { 13 } else { 12 };
    let name = match &self.connection {
      Connection::Server(server) => server.server_name().unwrap_or_default().to_owned(),
      Connection::Client(_) => self.name.clone(),
    };
    Security { version, name }
  }

  /// Sends what is ready. False if the system takes no more for now.
  pub fn flush(&mut self, socket: &mut TcpStream) -> Result<bool, Error> {
    while self.connection.wants_write() {
      match self.connection.write_tls(&mut Whole(socket)) {
        Ok(0) => return Err(ErrorKind::BrokenPipe.into()),
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(false),
        Err(error) if error.kind() == ErrorKind::Interrupted => {}
        Err(error) => return Err(error),
      }
    }
    Ok(true)
  }

  /// Encrypts a part of these bytes, for the next `flush`.
  pub fn write(&mut self, bytes: &[u8]) -> Result<usize, Error> {
    match self.connection.writer().write(bytes)? {
      0 => Err(ErrorKind::WriteZero.into()),
      count => Ok(count),
    }
  }

  pub fn receive(&mut self, socket: &mut TcpStream, buffer: &mut Buffer) -> Result<Received, Problem> {
    let count = loop {
      match self.connection.read_tls(socket) {
        Err(error) if error.kind() == ErrorKind::Interrupted => {}
        Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(Received::Blocked),
        other => break other?,
      }
    };
    if count == 0 {
      // Without a goodbye, someone in the middle could have cut it.
      return Err(Problem::cut());
    }
    let arrived = match self.connection.process_new_packets() {
      Ok(arrived) => arrived,
      Err(error) => {
        // The other side receives the reason, if it still listens.
        let _ = self.flush(socket);
        return Err(error.into());
      }
    };
    let mut bytes = vec![0; arrived.plaintext_bytes_to_read()];
    self.connection.reader().read_exact(&mut bytes)?;
    buffer.add(&bytes);
    Ok(if arrived.peer_has_closed() { Received::End } else { Received::Something })
  }

  /// The goodbye, for the next `flush`.
  pub fn finish(&mut self) {
    self.connection.send_close_notify();
  }
}
