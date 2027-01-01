//! Writes the head of a response, and its body if it is known.

use crate::Invalid;
use crate::date;

/// What goes after the head.
#[derive(Clone, Copy, Debug)]
pub enum Content<'b> {
  Body(&'b [u8]),
  /// The size of a body that is not sent, for HEAD.
  Only(usize),
  /// Calls to `chunk` will follow.
  Chunks,
  /// The body goes on until the connection ends, for HTTP/1.0.
  UntilEnd,
  /// The connection is for another protocol now.
  Upgrade,
}

/// The protocol gives these ones.
pub(crate) const OWN: [&str; 3] = ["content-length", "transfer-encoding", "connection"];

pub fn respond(
  status: u16,
  headers: &[(&str, &str)],
  content: Content<'_>,
  keep: bool,
) -> Result<Vec<u8>, Invalid> {
  if !(100..=599).contains(&status) {
    return Err(Invalid::new(500, format!("A status goes from 100 to 599, and this is {status}")));
  }
  let mut head = format!("HTTP/1.1 {status} {}\r\n", reason(status));
  let mut dated = false;
  for (name, value) in headers {
    check(name, value)?;
    dated |= name.eq_ignore_ascii_case("date");
    let own = OWN.iter().any(|own| name.eq_ignore_ascii_case(own));
    if own && !matches!(content, Content::Upgrade) {
      return Err(Invalid::new(500, format!("The server writes the header '{name}'")));
    }
    for part in [name, ": ", value, "\r\n"] {
      head.push_str(part);
    }
  }
  if !dated {
    head.push_str(&format!("date: {}\r\n", date::now()));
  }
  // These never have a body, and their size would say another thing.
  let bare = status < 200 || status == 204 || status == 304;
  match content {
    Content::Body(_) | Content::Only(_) | Content::Chunks if bare => {}
    Content::Body(body) => head.push_str(&format!("content-length: {}\r\n", body.len())),
    Content::Only(length) => head.push_str(&format!("content-length: {length}\r\n")),
    Content::Chunks => head.push_str("transfer-encoding: chunked\r\n"),
    Content::UntilEnd | Content::Upgrade => {}
  }
  if !keep && !matches!(content, Content::Upgrade) {
    head.push_str("connection: close\r\n");
  }
  head.push_str("\r\n");
  let mut bytes = head.into_bytes();
  if let Content::Body(body) = content
    && !bare
  {
    bytes.extend_from_slice(body);
  }
  Ok(bytes)
}

pub(crate) fn is_token(name: &str) -> bool {
  let valid = |byte: u8| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte);
  !name.is_empty() && name.bytes().all(valid)
}

/// A line break in a header would let someone write other ones.
pub(crate) fn check(name: &str, value: &str) -> Result<(), Invalid> {
  if !is_token(name) {
    return Err(Invalid::new(500, format!("'{}' is not a name for a header", name.escape_debug())));
  }
  if value.chars().any(|letter| letter.is_control() && letter != '\t') {
    return Err(Invalid::new(
      500,
      format!("The header '{name}' has a line break or another control character"),
    ));
  }
  Ok(())
}

fn reason(status: u16) -> &'static str {
  match status {
    100 => "Continue",
    101 => "Switching Protocols",
    200 => "OK",
    201 => "Created",
    202 => "Accepted",
    204 => "No Content",
    206 => "Partial Content",
    301 => "Moved Permanently",
    302 => "Found",
    303 => "See Other",
    304 => "Not Modified",
    307 => "Temporary Redirect",
    308 => "Permanent Redirect",
    400 => "Bad Request",
    401 => "Unauthorized",
    403 => "Forbidden",
    404 => "Not Found",
    405 => "Method Not Allowed",
    406 => "Not Acceptable",
    408 => "Request Timeout",
    409 => "Conflict",
    410 => "Gone",
    411 => "Length Required",
    412 => "Precondition Failed",
    413 => "Content Too Large",
    414 => "URI Too Long",
    415 => "Unsupported Media Type",
    416 => "Range Not Satisfiable",
    418 => "I'm a teapot",
    422 => "Unprocessable Content",
    426 => "Upgrade Required",
    429 => "Too Many Requests",
    431 => "Request Header Fields Too Large",
    500 => "Internal Server Error",
    501 => "Not Implemented",
    502 => "Bad Gateway",
    503 => "Service Unavailable",
    504 => "Gateway Timeout",
    505 => "HTTP Version Not Supported",
    _ => "",
  }
}
