//! Messages with a header that says their length.

use std::io::{self, BufRead, Read, Write};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;
use serde_json::{Value, json};

/// Nobody writes a program of this size. A wrong length should not fill the
/// memory.
const LONGEST_MESSAGE: u64 = 256 << 20;

/// The next message. None at the end of the input.
pub(crate) fn read(input: &mut dyn BufRead) -> io::Result<Option<Vec<u8>>> {
  let mut length = None;
  loop {
    let mut line = String::new();
    if input.read_line(&mut line)? == 0 {
      return Ok(None);
    }
    let line = line.trim_end();
    if line.is_empty() {
      break;
    }
    if let Some((name, value)) = line.split_once(':')
      && name.eq_ignore_ascii_case("content-length")
    {
      length = value.trim().parse().ok().filter(|&length| length <= LONGEST_MESSAGE);
    }
  }
  let wrong = || io::Error::new(io::ErrorKind::InvalidData, "Expected a Content-Length");
  let length = length.ok_or_else(wrong)?;
  let mut body = Vec::new();
  input.take(length).read_to_end(&mut body)?;
  Ok((body.len() as u64 == length).then_some(body))
}

/// The editor. Every thread can write to it.
#[derive(Clone)]
pub(crate) struct Client(Arc<Mutex<dyn Write + Send>>);

impl Client {
  pub(crate) fn new(output: impl Write + Send + 'static) -> Self {
    Self(Arc::new(Mutex::new(output)))
  }

  fn send(&self, message: &Value) {
    let body = message.to_string();
    let mut output = self.0.lock().unwrap_or_else(PoisonError::into_inner);
    // An editor that is gone also closes the input, which ends the server.
    let _ = write!(output, "Content-Length: {}\r\n\r\n{body}", body.len()).and_then(|()| output.flush());
  }

  pub(crate) fn notify(&self, method: &str, params: &impl Serialize) {
    self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
  }

  pub(crate) fn request(&self, id: &str, method: &str, params: &Value) {
    self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
  }

  pub(crate) fn answer(&self, id: &Value, result: &Value) {
    self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }));
  }

  pub(crate) fn refuse(&self, id: &Value, code: i32, message: &str) {
    self.send(&json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }));
  }
}

#[cfg(test)]
mod tests {
  use super::read;

  #[test]
  fn messages() {
    let mut input = &b"Content-Length: 2\r\n\r\n{}content-length:3\r\nOther: x\r\n\r\n[1]"[..];
    assert_eq!(read(&mut input).unwrap().unwrap(), b"{}");
    assert_eq!(read(&mut input).unwrap().unwrap(), b"[1]");
    assert!(read(&mut input).unwrap().is_none());
  }

  #[test]
  fn wrong_messages() {
    assert!(read(&mut &b"Content-Length: 9\r\n\r\n{}"[..]).unwrap().is_none());
    for text in ["Content-Length: x\r\n\r\n{}", "\r\n{}", "Content-Length: 99999999999999\r\n\r\n"] {
      assert!(read(&mut text.as_bytes()).is_err(), "{text}");
    }
  }
}
