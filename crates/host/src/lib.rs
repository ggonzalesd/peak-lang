//! Files, processes and connections. The disk works in a few threads and each process that
//! someone waits for has its own, so the program goes on.

mod files;
mod folders;
mod http;
mod lines;
mod network;
mod pool;
mod processes;
mod signals;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use files::OpenFile;
use network::Network;
use pool::Pool;
use processes::Process;
use signals::Signals;

/// What a standard module asks for. Each operation knows what its values are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Job {
  pub operation: String,
  pub numbers: Vec<i64>,
  pub texts: Vec<String>,
  pub bytes: Vec<u8>,
}

impl Job {
  fn number(&self, index: usize) -> i64 {
    self.numbers.get(index).copied().unwrap_or(0)
  }

  fn text(&self, index: usize) -> &str {
    self.texts.get(index).map_or("", String::as_str)
  }
}

/// The first number is zero, or the kind of the failure, whose message is the
/// first text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reply {
  pub numbers: Vec<i64>,
  pub texts: Vec<String>,
  pub bytes: Vec<u8>,
}

impl Reply {
  fn numbers(values: &[i64]) -> Self {
    Self { numbers: [&[0], values].concat(), ..Self::default() }
  }

  fn text(text: String) -> Self {
    Self::texts(vec![text])
  }

  fn texts(texts: Vec<String>) -> Self {
    Self { numbers: vec![0], texts, bytes: Vec::new() }
  }
}

#[derive(Debug)]
struct Failure {
  kind: i64,
  message: String,
}

impl Failure {
  fn other(message: impl Into<String>) -> Self {
    Self { kind: 4, message: message.into() }
  }

  fn reply(self) -> Reply {
    Reply { numbers: vec![self.kind], texts: vec![self.message], bytes: Vec::new() }
  }
}

impl From<std::io::Error> for Failure {
  fn from(error: std::io::Error) -> Self {
    use std::io::ErrorKind;
    let kind = match error.kind() {
      ErrorKind::NotFound => 1,
      ErrorKind::AlreadyExists => 2,
      ErrorKind::PermissionDenied => 3,
      _ => 4,
    };
    let text = error.to_string();
    let message = text.split(" (os error").next().unwrap_or(&text);
    Self { kind, message: message.to_owned() }
  }
}

/// A text of a program is UTF-8 without zeros.
fn text(bytes: Vec<u8>) -> Result<String, Failure> {
  if bytes.contains(&0) {
    return Err(Failure::other("This is not text, because it has a zero byte"));
  }
  String::from_utf8(bytes).map_err(|_| Failure::other("This is not text in UTF-8"))
}

fn is_network(operation: &str) -> bool {
  operation.starts_with("net.") || operation.starts_with("http.")
}

enum Outcome {
  Reply(Reply),
  /// A file that nobody has if the task that wanted it has left.
  Opened(File),
  /// The network has the answer.
  Arrived,
  /// Or none, if nobody will wait for signals again.
  Signal(Option<usize>),
}

type Worked = Result<Outcome, Failure>;

/// What a program has open, and what works for it.
pub struct Host {
  arguments: Vec<String>,
  files: HashMap<i64, Arc<OpenFile>>,
  processes: HashMap<i64, Arc<Process>>,
  /// The number of the last file, process or job.
  last: i64,
  abandoned: HashSet<i64>,
  network: Network,
  signals: Signals,
  pool: Pool,
  /// A thread for each library of C that only works in one at a time.
  lines: HashMap<String, Pool>,
  sender: Sender<(i64, Worked)>,
  receiver: Receiver<(i64, Worked)>,
  /// What to do when there is a reply, if nobody waits for it in `wait`.
  notify: Option<Notify>,
}

pub type Notify = Arc<dyn Fn() + Send + Sync>;

impl Host {
  pub fn new(arguments: Vec<String>) -> Self {
    let (sender, receiver) = channel();
    Self {
      arguments,
      files: HashMap::new(),
      processes: HashMap::new(),
      last: 0,
      abandoned: HashSet::new(),
      network: Network::default(),
      signals: Signals::default(),
      pool: Pool::default(),
      lines: HashMap::new(),
      sender,
      receiver,
      notify: None,
    }
  }

  pub fn notify(&mut self, notify: Notify) {
    self.notify = Some(notify);
  }

  fn next(&mut self) -> i64 {
    self.last += 1;
    self.last
  }

  /// Work that can take long, whose reply is empty. The one of a line goes in
  /// order in a thread of its own, and the rest has a new thread.
  pub fn work(&mut self, line: Option<&str>, work: impl FnOnce() + Send + 'static) -> i64 {
    let number = self.next();
    let (sender, notify) = (self.sender.clone(), self.notify.clone());
    let work = move || {
      work();
      drop(sender.send((number, Ok(Outcome::Reply(Reply::default())))));
      if let Some(notify) = notify {
        notify();
      }
    };
    let started = match line {
      Some(line) => match self.lines.get_mut(line) {
        Some(pool) => pool.run(Box::new(work)),
        None => self.lines.entry(line.to_owned()).or_insert_with(Pool::single).run(Box::new(work)),
      },
      None => std::thread::Builder::new().spawn(work).map(drop).map_err(Failure::from),
    };
    if let Err(failure) = started {
      let _ = self.sender.send((number, Err(failure)));
      if let Some(notify) = &self.notify {
        notify();
      }
    }
    number
  }

  /// Starts an operation, whose reply `wait` gives with this number.
  pub fn start(&mut self, job: Job) -> i64 {
    let number = self.next();
    let sender = self.sender.clone();
    // Nobody receives it after the end of the program.
    let notify = self.notify.clone();
    let send = move |worked| {
      drop(sender.send((number, worked)));
      if let Some(notify) = notify {
        notify();
      }
    };
    let started = if is_network(&job.operation) {
      self.network.start(number, job, Box::new(move || send(Ok(Outcome::Arrived))), &mut self.pool)
    } else if job.operation == "signals.next" {
      let waits = Box::new(move |kind| send(Ok(Outcome::Signal(kind))));
      self.signals.next(number, job.number(0).cast_unsigned(), waits);
      Ok(())
    } else {
      self.send_to_thread(job, send)
    };
    if let Err(failure) = started {
      let _ = self.sender.send((number, Err(failure)));
      if let Some(notify) = &self.notify {
        notify();
      }
    }
    number
  }

  fn send_to_thread(&mut self, job: Job, send: impl FnOnce(Worked) + Send + 'static) -> Result<(), Failure> {
    if job.operation.starts_with("file.") {
      let file = self.files.get(&job.number(0)).ok_or_else(|| Failure::other("The file is closed"))?;
      let file = Arc::clone(file);
      // The thread that gets the file runs its oldest operation.
      file.add(Box::new(move |file| send(files::work(file, &job))));
      return self.pool.run(Box::new(move || file.run_next()));
    }
    if job.operation.starts_with("process.") {
      let process = self.process(job.number(0))?;
      let work = move || send(process.work(&job).map(Outcome::Reply));
      std::thread::Builder::new().spawn(work)?;
      return Ok(());
    }
    self.pool.run(Box::new(move || send(folders::work(&job))))
  }

  fn process(&self, number: i64) -> Result<Arc<Process>, Failure> {
    self.processes.get(&number).cloned().ok_or_else(|| Failure::other("The process is closed"))
  }

  /// An operation that does not wait.
  pub fn call(&mut self, job: &Job) -> Reply {
    self.now(job).unwrap_or_else(Failure::reply)
  }

  fn now(&mut self, job: &Job) -> Result<Reply, Failure> {
    match &*job.operation {
      operation if is_network(operation) => network::now(job),
      "args" => Ok(Reply { numbers: vec![0], texts: self.arguments.clone(), bytes: Vec::new() }),
      "env" => match std::env::var_os(job.text(0)).filter(|_| processes::is_variable(job.text(0))) {
        Some(value) => Ok(Reply::text(text(value.into_encoded_bytes())?)),
        None => Ok(Reply::numbers(&[])),
      },
      "cwd" => Ok(Reply::text(text(std::env::current_dir()?.into_os_string().into_encoded_bytes())?)),
      "spawn" => {
        let process = Process::start(job)?;
        let (number, id) = (self.next(), process.id());
        self.processes.insert(number, Arc::new(process));
        Ok(Reply::numbers(&[number, id]))
      }
      "signals.open" => {
        let number = self.signals.open(&job.numbers)?;
        Ok(Reply::numbers(&[number.cast_signed()]))
      }
      "signals.close" => {
        self.signals.close(job.number(0).cast_unsigned());
        Ok(Reply::numbers(&[]))
      }
      // Closing twice is not an error.
      "kill" => {
        if let Some(process) = self.processes.remove(&job.number(0)) {
          process.kill()?;
        }
        Ok(Reply::numbers(&[]))
      }
      // The operations that already started go on.
      "close" => {
        self.files.remove(&job.number(0));
        Ok(Reply::numbers(&[]))
      }
      "remove_temp" => {
        std::fs::remove_dir_all(job.text(0))?;
        Ok(Reply::numbers(&[]))
      }
      other => Err(Failure::other(format!("Unknown operation '{other}'"))),
    }
  }

  pub fn abandon(&mut self, number: i64) {
    match self.signals.abandon(number) {
      Some(true) => return,
      Some(false) => {
        self.abandoned.insert(number);
        return;
      }
      None => {}
    }
    // An operation of the network that had no answer will never have one.
    if self.network.abandon(number).unwrap_or(true) {
      self.abandoned.insert(number);
    }
  }

  pub fn wait(&mut self, time: Duration) -> Option<(i64, Reply)> {
    let (number, worked) = self.receiver.recv_timeout(time).ok()?;
    let watch = self.signals.end(number);
    if self.abandoned.remove(&number) {
      if let (Some(watch), Ok(Outcome::Signal(Some(kind)))) = (watch, worked) {
        Signals::give_back(watch, kind);
      }
      return None;
    }
    let reply = match worked {
      Ok(Outcome::Reply(reply)) => reply,
      Ok(Outcome::Opened(file)) => {
        let handle = self.next();
        self.files.insert(handle, Arc::new(OpenFile::new(file)));
        Reply::numbers(&[handle])
      }
      Ok(Outcome::Arrived) => self.network.reply(number).unwrap_or_else(Failure::reply),
      Ok(Outcome::Signal(kind)) => Reply::numbers(&[kind.map_or(-1, |kind| kind as i64)]),
      Err(failure) => failure.reply(),
    };
    Some((number, reply))
  }
}
