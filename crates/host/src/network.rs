//! What `std/net` asks for.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use peak_net::{
  Answer, Binding, Connecting, Kind, Listener, Operation, Options, Problem, Reactor, Ring, Slot, Socket,
  Stream, Want, check_authority, check_identity, client_config, literal, make_identity, resolve,
  server_config, time_limit,
};

use crate::pool::Pool;
use crate::{Failure, Job, Reply, http, text};

impl From<Problem> for Failure {
  fn from(problem: Problem) -> Self {
    Self { kind: problem.kind as i64, message: problem.message }
  }
}

enum Waiting {
  Stream(Arc<Stream>),
  /// It starts to encrypt.
  Securing(Arc<Stream>),
  Listener(Arc<Listener>),
  Connecting(Arc<Connecting>),
  /// The name of an address. It cannot leave.
  Binding,
}

/// How a program receives the bytes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Form {
  Bytes,
  Text,
  Line,
  /// Of a request.
  Head,
  /// Of a response.
  Answer,
  Chunks {
    limit: usize,
    as_text: bool,
  },
}

struct Started {
  id: u64,
  slot: Arc<Slot>,
  waiting: Waiting,
  form: Form,
}

/// The operations of a program that have no reply yet.
#[derive(Default)]
pub struct Network {
  started: HashMap<i64, Started>,
}

pub fn size(number: i64) -> usize {
  usize::try_from(number).unwrap_or(0)
}

/// From `no_delay`, `keep_alive`, `receive_buffer` and `send_buffer`.
fn options(job: &Job, first: usize) -> Options {
  let buffer = |index| Some(size(job.number(first + index))).filter(|&size| size > 0);
  Options {
    no_delay: job.number(first) != 0,
    keep_alive: time_limit(job.number(first + 1)),
    receive_buffer: buffer(2),
    send_buffer: buffer(3),
  }
}

fn port(number: i64) -> Result<u16, Failure> {
  u16::try_from(number).map_err(|_| {
    Problem::new(Kind::Other, format!("a port goes from 0 to 65535, and this is {number}")).into()
  })
}

impl Network {
  /// The reply is ready when it rings.
  pub fn start(&mut self, number: i64, job: Job, ring: Ring, pool: &mut Pool) -> Result<(), Failure> {
    let reactor = Reactor::get()?;
    // The second number is the time, if there is one.
    let timed = !matches!(&*job.operation, "net.accept" | "net.listen");
    let due = time_limit(if timed { job.number(1) } else { 0 }).map(|time| Instant::now() + time);
    let handle = job.number(0).cast_unsigned();
    // Before the operation exists, because it would never ring.
    let found = match &*job.operation {
      "net.accept" => match reactor.listener(handle) {
        Some(listener) => Waiting::Listener(listener),
        // The program reads it as the end.
        None => return Err(Problem::closed().into()),
      },
      "net.listen" | "net.connect" => {
        port(job.number(0))?;
        Waiting::Binding
      }
      _ => Waiting::Stream(reactor.stream(handle)?),
    };
    let operation = Operation::new(reactor, due, ring);
    let (id, slot) = (operation.id(), operation.slot());
    let mut form = Form::Bytes;
    let waiting = match found {
      Waiting::Listener(listener) => {
        listener.accept(operation);
        Waiting::Listener(listener)
      }
      Waiting::Stream(stream) => {
        let http = job.operation.starts_with("http.");
        if job.operation == "net.start_tls" {
          start_tls(&stream, job, operation, pool)?;
          Waiting::Securing(stream)
        } else {
          form = if http { http::send_to } else { send_to }(&stream, job, operation)?;
          Waiting::Stream(stream)
        }
      }
      _ if job.operation == "net.connect" => Waiting::Connecting(connect(reactor, &job, operation, pool)?),
      _ => {
        listen(reactor, job, operation, pool)?;
        Waiting::Binding
      }
    };
    self.started.insert(number, Started { id, slot, waiting, form });
    Ok(())
  }

  /// Nobody waits for it. Whether its answer already rang, or will. `None` if it
  /// is not of the network.
  pub fn abandon(&mut self, number: i64) -> Option<bool> {
    let Started { id, slot, waiting, .. } = self.started.remove(&number)?;
    Some(match waiting {
      Waiting::Stream(stream) => stream.leave(id, &slot),
      // Nobody can use a connection that is half encrypted.
      Waiting::Securing(stream) => {
        let rang = stream.leave(id, &slot);
        if let Ok(reactor) = Reactor::get() {
          reactor.close(stream.number());
        }
        rang
      }
      Waiting::Listener(listener) => listener.leave(id, &slot),
      Waiting::Connecting(connecting) => connecting.leave(&slot),
      Waiting::Binding => {
        if let Some(Ok(Answer::Listener(listener))) = slot.take() {
          listener.close();
        }
        true
      }
    })
  }

  pub fn reply(&mut self, number: i64) -> Result<Reply, Failure> {
    let started = self.started.remove(&number);
    let started = started.ok_or_else(|| Failure::other("An operation that nobody started"))?;
    let answer = started.slot.take().ok_or_else(|| Failure::other("An operation without its answer"))?;
    let reactor = Reactor::get()?;
    if let (Err(problem), Form::Head, Waiting::Stream(stream)) = (&answer, started.form, &started.waiting) {
      // Without a request, nobody waits for an answer.
      return match problem.kind {
        Kind::TimedOut if stream.is_empty() => Ok(Reply::numbers(&[0])),
        Kind::TimedOut => {
          Err(Failure { kind: 408, message: "the request did not arrive in time".to_owned() })
        }
        Kind::TooLong => Err(Failure { kind: 431, message: "the headers are too long".to_owned() }),
        _ => Err(problem.clone().into()),
      };
    }
    match answer? {
      Answer::Written | Answer::Stream(None) => Ok(Reply::numbers(&[])),
      Answer::Bytes(bytes) => received(bytes, started.form),
      Answer::Stream(Some(stream)) => {
        let (local, remote) = (stream.local, stream.remote);
        let (number, security) = (stream.number(), stream.security());
        reactor.open(number, Socket::Stream(stream));
        let mut numbers = vec![0, number.cast_signed(), local.port().into(), remote.port().into()];
        let mut texts = vec![local.ip().to_string(), remote.ip().to_string()];
        if let Some(security) = security {
          numbers.push(security.version.into());
          texts.push(security.name);
        }
        Ok(Reply { numbers, texts, bytes: Vec::new() })
      }
      Answer::Listener(listener) => {
        let (local, number) = (listener.local, listener.number());
        reactor.open(number, Socket::Listener(listener));
        Ok(Reply {
          numbers: vec![0, number.cast_signed(), local.port().into()],
          texts: vec![local.ip().to_string()],
          bytes: Vec::new(),
        })
      }
    }
  }
}

fn received(mut bytes: Vec<u8>, form: Form) -> Result<Reply, Failure> {
  match form {
    Form::Head => return http::head(&bytes),
    Form::Answer => return http::answer(&bytes),
    Form::Chunks { limit, as_text } => return http::chunks(&bytes, limit, as_text),
    _ => {}
  }
  // A line at least has its line break, except the last one.
  if form == Form::Line && bytes.is_empty() {
    return Ok(Reply::numbers(&[]));
  }
  if form == Form::Line && bytes.ends_with(b"\n") {
    bytes.pop();
    if bytes.ends_with(b"\r") {
      bytes.pop();
    }
  }
  if form == Form::Bytes {
    return Ok(Reply { numbers: vec![0], texts: Vec::new(), bytes });
  }
  text(bytes).map(Reply::text).map_err(|failure| Problem::new(Kind::Other, failure.message).into())
}

fn send_to(stream: &Arc<Stream>, job: Job, operation: Operation) -> Result<Form, Failure> {
  let limit = size(job.number(2));
  let (want, form) = match &*job.operation {
    "net.read" => (Want::Some(limit), Form::Bytes),
    "net.exact" => (Want::Exact(limit), Form::Bytes),
    "net.line" => (Want::Line(limit), Form::Line),
    "net.text" => (Want::Rest(limit), Form::Text),
    "net.write" => {
      let bytes = match job.texts.into_iter().next() {
        Some(text) => text.into_bytes(),
        None => job.bytes,
      };
      stream.write(bytes, operation);
      return Ok(Form::Bytes);
    }
    other => return Err(Failure::other(format!("Unknown operation '{other}'"))),
  };
  stream.read(want, operation);
  Ok(form)
}

/// The numbers: the port, the time and the options. The texts: the host, and
/// the address of this side if there is one.
fn connect(
  reactor: &'static Reactor,
  job: &Job,
  operation: Operation,
  pool: &mut Pool,
) -> Result<Arc<Connecting>, Failure> {
  let port = port(job.number(0))?;
  let from = match job.text(1) {
    "" => None,
    from => {
      let invalid = || Problem::new(Kind::Other, format!("'{from}' is not an IP address"));
      Some(from.parse().map_err(|_| invalid())?)
    }
  };
  let connecting = Connecting::new(reactor, options(job, 2), from, operation);
  let host = job.text(0).to_owned();
  if let Some(address) = literal(&host, port) {
    connecting.begin(Ok([address].into()));
  } else {
    let connecting = Arc::clone(&connecting);
    pool.run(Box::new(move || connecting.begin(resolve(&host, port))))?;
  }
  Ok(connecting)
}

/// The numbers: the port, the backlog, `reuse_port`, `only_ipv6` and the
/// options of its connections. The text is the host.
fn listen(reactor: &'static Reactor, job: Job, operation: Operation, pool: &mut Pool) -> Result<(), Failure> {
  let port = port(job.number(0))?;
  let binding = Binding {
    backlog: i32::try_from(job.number(1)).unwrap_or(i32::MAX),
    reuse_port: job.number(2) != 0,
    only_ipv6: job.number(3) != 0,
    options: options(&job, 4),
  };
  let work = move || {
    let host = job.text(0);
    let found = match literal(host, port) {
      Some(address) => Ok(address),
      None => resolve(host, port).and_then(|found| {
        found.front().copied().ok_or_else(|| Problem::new(Kind::NotFound, "the name has no address"))
      }),
    };
    let opened = found.and_then(|address| Listener::open(reactor, address, &binding));
    operation.answer(reactor, opened.map(Answer::Listener));
  };
  pool.run(Box::new(work))
}

/// The texts: the name of the server, and the certificates to trust besides the
/// ones of the system, whose files take a moment the first time.
fn start_tls(stream: &Arc<Stream>, job: Job, operation: Operation, pool: &mut Pool) -> Result<(), Failure> {
  let stream = Arc::clone(stream);
  pool.run(Box::new(move || {
    let config = client_config(job.texts.get(1..).unwrap_or_default());
    stream.start_tls(config, job.text(0), operation);
  }))
}

/// What does not wait. Closing twice is not an error.
pub fn now(job: &Job) -> Result<Reply, Failure> {
  let reactor = Reactor::get()?;
  let number = job.number(0).cast_unsigned();
  match &*job.operation {
    "http.ended" => {
      let ended = reactor.stream(number).map_or(true, |stream| stream.has_ended());
      return Ok(Reply::numbers(&[ended.into()]));
    }
    "http.quiet" => {
      let quiet = reactor.stream(number).is_ok_and(|stream| stream.is_quiet());
      return Ok(Reply::numbers(&[quiet.into()]));
    }
    "net.secure" => {
      let listener = reactor.listener(number).ok_or_else(Problem::closed)?;
      listener.secure(server_config(&job.texts)?);
    }
    "net.identity" => check_identity(job.text(0), job.text(1))?,
    "net.authority" => check_authority(job.text(0))?,
    "net.make_identity" => {
      let (certificate, key) = make_identity(job.texts.clone())?;
      return Ok(Reply::texts(vec![certificate, key]));
    }
    "net.close" => reactor.close(number),
    "net.finish" => reactor.stream(number)?.finish(),
    "net.abort" => {
      if let Ok(stream) = reactor.stream(number) {
        stream.cut();
      }
      reactor.close(number);
    }
    other => return Err(Failure::other(format!("Unknown operation '{other}'"))),
  }
  Ok(Reply::numbers(&[]))
}
