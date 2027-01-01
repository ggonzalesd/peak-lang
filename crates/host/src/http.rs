//! What `std/http` asks for. Its operations work on the connections of
//! `std/net`. The kind of a failure from 100 on is the status that answers it.

use std::sync::Arc;

use peak_http::{
  Body, Content, Invalid, Sent, ask, chunk, chunked_end, head_end, join_chunks, read_answer, read_head,
  respond,
};
use peak_net::{Operation, Stream, Want, time_limit};

use crate::network::{Form, size};
use crate::{Failure, Job, Reply, text};

impl From<Invalid> for Failure {
  fn from(invalid: Invalid) -> Self {
    Self { kind: invalid.status.into(), message: invalid.message }
  }
}

/// The first two numbers are always the connection and the time.
pub fn send_to(stream: &Arc<Stream>, job: Job, operation: Operation) -> Result<Form, Failure> {
  let limit = size(job.number(2));
  match &*job.operation {
    // The time is for the first byte, and the fourth number for the rest.
    "http.head" => {
      let then = time_limit(job.number(3));
      stream.read(Want::Frame { end: head_end, limit, then }, operation);
      Ok(Form::Head)
    }
    "http.answer" => {
      stream.read(Want::Frame { end: head_end, limit, then: None }, operation);
      Ok(Form::Answer)
    }
    "http.ask" => {
      stream.write(request(&job)?, operation);
      Ok(Form::Bytes)
    }
    // The limit, the size, -1 for chunks or -2 until the end, and whether it is
    // text.
    "http.body" => {
      let as_text = job.number(4) != 0;
      if let Ok(length) = usize::try_from(job.number(3)) {
        stream.read(Want::Exact(length), operation);
        return Ok(if as_text { Form::Text } else { Form::Bytes });
      }
      if job.number(3) == -2 {
        stream.read(Want::Rest(limit), operation);
        return Ok(if as_text { Form::Text } else { Form::Bytes });
      }
      // The sizes of the chunks also take place.
      let most = limit.saturating_mul(2).saturating_add(64 * 1024);
      stream.read(Want::Frame { end: chunked_end, limit: most, then: None }, operation);
      Ok(Form::Chunks { limit, as_text })
    }
    "http.closed" => {
      stream.watch_end(operation);
      Ok(Form::Bytes)
    }
    "http.respond" => {
      stream.write(response(&job)?, operation);
      Ok(Form::Bytes)
    }
    "http.chunk" => {
      let bytes = job.texts.first().map_or(&*job.bytes, |text| text.as_bytes());
      stream.write(chunk(bytes), operation);
      Ok(Form::Bytes)
    }
    other => Err(Failure::other(format!("Unknown operation '{other}'"))),
  }
}

/// The numbers: the status, whether the connection goes on, and how the
/// body goes. The texts: the body, and the names and values of the headers.
fn response(job: &Job) -> Result<Vec<u8>, Failure> {
  let status = u16::try_from(job.number(2)).unwrap_or(0);
  let content = match job.number(4) {
    0 => Content::Body(job.text(0).as_bytes()),
    1 => Content::Body(&job.bytes),
    2 => Content::Only(job.text(0).len().max(job.bytes.len())),
    3 => Content::Chunks,
    4 => Content::UntilEnd,
    _ => Content::Upgrade,
  };
  Ok(respond(status, &pairs(job, 1), content, job.number(3) != 0)?)
}

/// The third number says how the body goes, and the fourth one whether the
/// connection is for more requests. The texts: the body, the method, the
/// target, and the names and values of the headers.
fn request(job: &Job) -> Result<Vec<u8>, Failure> {
  let sent = match job.number(2) {
    0 => Sent::Nothing,
    1 => Sent::Body(job.text(0).as_bytes()),
    2 => Sent::Body(&job.bytes),
    _ => Sent::Chunks,
  };
  Ok(ask(job.text(1), job.text(2), &pairs(job, 3), sent, job.number(3) != 0)?)
}

fn pairs(job: &Job, first: usize) -> Vec<(&str, &str)> {
  let texts = job.texts.get(first..).unwrap_or_default();
  texts.as_chunks::<2>().0.iter().map(|[name, value]| (&**name, &**value)).collect()
}

fn size_of(body: Body) -> i64 {
  match body {
    Body::Length(length) => i64::try_from(length).unwrap_or(i64::MAX),
    Body::Chunked => -1,
  }
}

/// The numbers: the status, the version, whether the connection goes on, and the
/// size of the body, -1 or -2 as in `http.body`. The texts are the headers.
pub fn answer(bytes: &[u8]) -> Result<Reply, Failure> {
  if bytes.is_empty() {
    return Err(Failure { kind: 3, message: "the server left without an answer".to_owned() });
  }
  let answer = read_answer(bytes)?;
  let length = answer.body.map_or(-2, size_of);
  let texts = answer.headers.into_iter().flat_map(|(name, value)| [name, value]).collect();
  let numbers = vec![0, answer.status.into(), answer.minor.into(), answer.keep.into(), length];
  Ok(Reply { numbers, texts, bytes: Vec::new() })
}

/// The numbers: whether there is a request, the version, whether the
/// connection goes on, the size of the body or -1, and whether the client waits
/// for permission. The texts: the method, the target and the headers.
pub fn head(bytes: &[u8]) -> Result<Reply, Failure> {
  // Only the end, or empty lines before it.
  if bytes.is_empty() {
    return Ok(Reply::numbers(&[0]));
  }
  let head = read_head(bytes)?;
  let length = size_of(head.body);
  let mut texts = vec![head.method, head.target];
  for (name, value) in head.headers {
    texts.extend([name, value]);
  }
  let numbers = vec![0, 1, head.minor.into(), head.keep.into(), length, head.expects.into()];
  Ok(Reply { numbers, texts, bytes: Vec::new() })
}

pub fn chunks(bytes: &[u8], limit: usize, as_text: bool) -> Result<Reply, Failure> {
  let body = join_chunks(bytes)?;
  if body.len() > limit {
    return Err(Failure { kind: 413, message: format!("the body is longer than {limit} bytes") });
  }
  if as_text { body_text(body) } else { Ok(Reply { numbers: vec![0], texts: Vec::new(), bytes: body }) }
}

pub fn body_text(bytes: Vec<u8>) -> Result<Reply, Failure> {
  text(bytes).map(Reply::text).map_err(|failure| Failure { kind: 400, ..failure })
}
