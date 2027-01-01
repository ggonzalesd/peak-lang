//! Writes the head of a request, and its body if it is known.

use crate::Invalid;
use crate::response::{OWN, check, is_token};

/// What goes after the head.
#[derive(Clone, Copy, Debug)]
pub enum Sent<'b> {
  Nothing,
  Body(&'b [u8]),
  /// Calls to `chunk` will follow.
  Chunks,
}

/// Without `keep`, its connection is only for this request. An error has the status 500, because
/// it is of the program.
pub fn ask(
  method: &str,
  target: &str,
  headers: &[(&str, &str)],
  sent: Sent<'_>,
  keep: bool,
) -> Result<Vec<u8>, Invalid> {
  if !is_token(method) {
    return Err(Invalid::new(500, format!("'{}' is not a method", method.escape_debug())));
  }
  // A space or a line break would let someone write another request.
  if target.is_empty() || !target.bytes().all(|byte| byte.is_ascii_graphic()) {
    return Err(Invalid::new(500, format!("'{}' is not a path", target.escape_debug())));
  }
  let mut head = format!("{method} {target} HTTP/1.1\r\n");
  for (name, value) in headers {
    check(name, value)?;
    if OWN.iter().any(|own| name.eq_ignore_ascii_case(own)) {
      return Err(Invalid::new(500, format!("The client writes the header '{name}'")));
    }
    for part in [name, ": ", value, "\r\n"] {
      head.push_str(part);
    }
  }
  match sent {
    Sent::Body(body) => head.push_str(&format!("content-length: {}\r\n", body.len())),
    // Some servers wait for the body of these ones.
    Sent::Nothing if matches!(method, "POST" | "PUT" | "PATCH") => head.push_str("content-length: 0\r\n"),
    Sent::Nothing => {}
    Sent::Chunks => head.push_str("transfer-encoding: chunked\r\n"),
  }
  head.push_str(if keep { "\r\n" } else { "connection: close\r\n\r\n" });
  let mut bytes = head.into_bytes();
  if let Sent::Body(body) = sent {
    bytes.extend_from_slice(body);
  }
  Ok(bytes)
}
