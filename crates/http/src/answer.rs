//! The first lines of a response that a server sent.

use crate::Invalid;
use crate::head::{Body, MOST_HEADERS, body_of, keeps, start_of_lines, value_text};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
  pub status: u16,
  /// 0 or 1, of HTTP/1.
  pub minor: u8,
  /// The names are in lower case.
  pub headers: Vec<(String, String)>,
  /// Without it, the body goes on until the connection ends.
  pub body: Option<Body>,
  /// The connection can have another request after this one.
  pub keep: bool,
}

pub fn read_answer(bytes: &[u8]) -> Result<Answer, Invalid> {
  let bytes = start_of_lines(bytes)?;
  let mut headers = [httparse::EMPTY_HEADER; MOST_HEADERS];
  let mut response = httparse::Response::new(&mut headers);
  let incomplete = || Invalid::bad("the response is not complete");
  match response.parse(bytes) {
    Ok(httparse::Status::Complete(_)) => {}
    Ok(httparse::Status::Partial) => return Err(incomplete()),
    Err(httparse::Error::TooManyHeaders) => return Err(Invalid::bad("the response has too many headers")),
    Err(httparse::Error::Version) => return Err(Invalid::bad("the server does not speak HTTP/1")),
    Err(error) => return Err(Invalid::bad(format!("the response is not HTTP: {error}"))),
  }
  let (status, minor) = (response.code.ok_or_else(incomplete)?, response.version.ok_or_else(incomplete)?);
  if !(100..=599).contains(&status) {
    return Err(Invalid::bad(format!("the response has the status {status}")));
  }
  let headers: Vec<(String, String)> = response
    .headers
    .iter()
    .map(|header| (header.name.to_ascii_lowercase(), value_text(header.value)))
    .collect();
  // These never have a body, even if they say its size.
  let bare = status < 200 || status == 204 || status == 304;
  let body = if bare { Some(Body::Length(0)) } else { body_of(&headers, minor)? };
  Ok(Answer { status, minor, body, keep: body.is_some() && keeps(&headers, minor), headers })
}
