//! The first lines of a request, until the empty one.

use crate::Invalid;

/// More names than these are not normal.
pub(crate) const MOST_HEADERS: usize = 128;

/// How the body arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
  Length(u64),
  Chunked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
  pub method: String,
  /// As it came, such as `/users?page=2`.
  pub target: String,
  /// 0 or 1, of HTTP/1.
  pub minor: u8,
  /// The names are in lower case.
  pub headers: Vec<(String, String)>,
  pub body: Body,
  /// The connection can have another request after this one.
  pub keep: bool,
  /// The client waits for a `100 Continue` before it sends the body.
  pub expects: bool,
}

/// How many bytes the head has, once its empty line arrived.
pub fn head_end(bytes: &[u8]) -> Option<usize> {
  // Empty lines before a request do not count.
  let start = bytes.iter().position(|byte| !matches!(byte, b'\r' | b'\n'))?;
  let rest = bytes.get(start..)?;
  let end = |mark: &[u8]| rest.windows(mark.len()).position(|part| part == mark).map(|at| at + mark.len());
  let found = match (end(b"\r\n\r\n"), end(b"\n\n")) {
    (Some(a), Some(b)) => a.min(b),
    (a, b) => a.or(b)?,
  };
  Some(start + found)
}

/// Without the empty lines before the first one.
pub(crate) fn start_of_lines(bytes: &[u8]) -> Result<&[u8], Invalid> {
  let start = bytes.iter().position(|byte| !matches!(byte, b'\r' | b'\n')).unwrap_or(0);
  let bytes = bytes.get(start..).unwrap_or_default();
  // A line that only ends with `\n` could mean another thing for a proxy.
  let alone = bytes.iter().enumerate().any(|(at, &byte)| {
    byte == b'\n' && at.checked_sub(1).and_then(|before| bytes.get(before)) != Some(&b'\r')
  });
  if alone {
    return Err(Invalid::bad("A line does not end with \\r\\n"));
  }
  Ok(bytes)
}

pub fn read_head(bytes: &[u8]) -> Result<Head, Invalid> {
  let bytes = start_of_lines(bytes)?;
  let mut headers = [httparse::EMPTY_HEADER; MOST_HEADERS];
  let mut request = httparse::Request::new(&mut headers);
  match request.parse(bytes) {
    Ok(httparse::Status::Complete(_)) => {}
    Ok(httparse::Status::Partial) => return Err(Invalid::bad("The request is not complete")),
    Err(httparse::Error::TooManyHeaders) => return Err(Invalid::new(431, "It has too many headers")),
    Err(httparse::Error::Version) => {
      return Err(Invalid::new(505, "Only HTTP/1.0 and HTTP/1.1 are supported"));
    }
    Err(error) => return Err(Invalid::bad(format!("The request is not HTTP: {error}"))),
  }
  let missing = || Invalid::bad("The request is not complete");
  let headers: Vec<(String, String)> = request
    .headers
    .iter()
    .map(|header| (header.name.to_ascii_lowercase(), value_text(header.value)))
    .collect();
  let minor = request.version.ok_or_else(missing)?;
  let hosts = headers.iter().filter(|(name, _)| name == "host").count();
  if hosts > 1 || (hosts == 0 && minor == 1) {
    return Err(Invalid::bad("A request needs one Host"));
  }
  let (method, target) = (request.method.ok_or_else(missing)?, request.path.ok_or_else(missing)?);
  Ok(Head {
    method: method.to_owned(),
    target: target.to_owned(),
    minor,
    body: body_of(&headers, minor)?.unwrap_or(Body::Length(0)),
    keep: keeps(&headers, minor),
    expects: minor == 1 && has(&headers, "expect", "100-continue"),
    headers,
  })
}

/// UTF-8, or Latin-1 as the old servers.
pub(crate) fn value_text(value: &[u8]) -> String {
  match std::str::from_utf8(value) {
    Ok(text) => text.to_owned(),
    Err(_) => value.iter().map(|&byte| char::from(byte)).collect(),
  }
}

/// The values of a name, which commas and repeated lines separate.
fn values<'h>(headers: &'h [(String, String)], wanted: &'h str) -> impl Iterator<Item = &'h str> {
  let lines = headers.iter().filter(move |(name, _)| name == wanted);
  lines.flat_map(|(_, value)| value.split(',')).map(str::trim)
}

fn has(headers: &[(String, String)], name: &str, wanted: &str) -> bool {
  values(headers, name).any(|value| value.eq_ignore_ascii_case(wanted))
}

pub(crate) fn keeps(headers: &[(String, String)], minor: u8) -> bool {
  if minor == 0 {
    return has(headers, "connection", "keep-alive");
  }
  !has(headers, "connection", "close")
}

/// Two ways to say the size could hide a second message, so that is an error.
/// `None` if it says nothing.
pub(crate) fn body_of(headers: &[(String, String)], minor: u8) -> Result<Option<Body>, Invalid> {
  let mut codings = values(headers, "transfer-encoding").peekable();
  let mut lengths = values(headers, "content-length").peekable();
  if codings.peek().is_some() {
    if lengths.peek().is_some() || minor == 0 {
      return Err(Invalid::bad("The size of the body is not clear"));
    }
    let chunked = codings.next().is_some_and(|coding| coding.eq_ignore_ascii_case("chunked"));
    if !chunked || codings.next().is_some() {
      return Err(Invalid::new(501, "Only the chunked encoding is supported"));
    }
    return Ok(Some(Body::Chunked));
  }
  let Some(first) = lengths.next() else { return Ok(None) };
  let digits = !first.is_empty() && first.bytes().all(|byte| byte.is_ascii_digit());
  let length = first.parse().ok().filter(|&length: &u64| digits && i64::try_from(length).is_ok());
  match length {
    Some(length) if lengths.all(|other| other == first) => Ok(Some(Body::Length(length))),
    _ => Err(Invalid::bad("Content-Length is not valid")),
  }
}
