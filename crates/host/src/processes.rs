//! Other programs that this one runs.

use std::io::{Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::lines::next_lines;
use crate::{Failure, Job, Reply, text};

/// The longest time between two looks at a process.
const LOOK: Duration = Duration::from_millis(20);

/// What `process.lines` reads while the process runs.
struct Stream {
  output: Option<ChildStdout>,
  rest: Vec<u8>,
  /// Another thread reads them, because a full pipe stops the process.
  errors: JoinHandle<std::io::Result<Vec<u8>>>,
}

pub struct Process {
  child: Mutex<Child>,
  input: Mutex<Vec<u8>>,
  stream: Mutex<Option<Stream>>,
  id: i64,
}

impl Process {
  /// The numbers: whether it keeps the output, and how many of the texts are
  /// arguments. The texts: the program, the folder, the arguments, and then
  /// the name and the value of each variable. The bytes are its input.
  pub fn start(job: &Job) -> Result<Self, Failure> {
    let mut command = Command::new(job.text(0));
    if !job.text(1).is_empty() {
      // Without this, a wrong folder would look like a missing program.
      if !std::fs::metadata(job.text(1))?.is_dir() {
        return Err(Failure::other(format!("'{}' is not a folder", job.text(1))));
      }
      command.current_dir(job.text(1));
    }
    let rest = job.texts.get(2..).unwrap_or_default();
    let count = usize::try_from(job.number(1)).unwrap_or(0);
    let (arguments, variables) = rest.split_at_checked(count).unwrap_or((rest, &[]));
    command.args(arguments);
    for [name, value] in variables.as_chunks::<2>().0 {
      if !is_variable(name) {
        return Err(Failure::other(format!("'{name}' is not the name of a variable")));
      }
      command.env(name, value);
    }
    if job.number(0) != 0 {
      command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    }
    let child = command.spawn()?;
    let id = i64::from(child.id());
    Ok(Self { child: Mutex::new(child), input: Mutex::new(job.bytes.clone()), stream: Mutex::new(None), id })
  }

  pub fn id(&self) -> i64 {
    self.id
  }

  fn child(&self) -> std::sync::MutexGuard<'_, Child> {
    self.child.lock().unwrap_or_else(PoisonError::into_inner)
  }

  pub fn work(&self, job: &Job) -> Result<Reply, Failure> {
    match &*job.operation {
      "process.wait" => Ok(Reply::numbers(&[code(self.ended()?)])),
      "process.lines" => self.lines(),
      "process.output" => self.output(),
      other => Err(Failure::other(format!("Unknown operation '{other}'"))),
    }
  }

  fn take_input(&self) -> Vec<u8> {
    std::mem::take(&mut *self.input.lock().unwrap_or_else(PoisonError::into_inner))
  }

  fn open_stream(&self) -> std::io::Result<Stream> {
    let (input, output, errors) = {
      let mut child = self.child();
      (child.stdin.take(), child.stdout.take(), child.stderr.take())
    };
    let bytes = self.take_input();
    std::thread::Builder::new().spawn(move || write(input, &bytes))?;
    let errors = std::thread::Builder::new().spawn(move || read(errors))?;
    Ok(Stream { output, rest: Vec::new(), errors })
  }

  /// The next lines of its output. After the last one, `output` gives the rest.
  fn lines(&self) -> Result<Reply, Failure> {
    let mut stream = self.stream.lock().unwrap_or_else(PoisonError::into_inner);
    let stream = match &mut *stream {
      Some(stream) => stream,
      empty => empty.insert(self.open_stream()?),
    };
    let Some(output) = &mut stream.output else { return Ok(Reply::texts(Vec::new())) };
    Ok(Reply::texts(next_lines(output, &mut stream.rest)?))
  }

  /// Writes and reads at the same time, because a full pipe stops the process.
  fn output(&self) -> Result<Reply, Failure> {
    let stream = self.stream.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(Stream { output, mut rest, errors }) = stream {
      rest.extend(read(output)?);
      let errors = errors.join().unwrap_or_else(|_| Err(lost_errors()))?;
      return self.written(rest, errors);
    }
    let (input, output, errors) = {
      let mut child = self.child();
      (child.stdin.take(), child.stdout.take(), child.stderr.take())
    };
    let bytes = self.take_input();
    let (output, errors) = std::thread::scope(|scope| {
      std::thread::Builder::new().spawn_scoped(scope, move || write(input, &bytes))?;
      let errors = std::thread::Builder::new().spawn_scoped(scope, move || read(errors))?;
      let output = read(output);
      let errors = errors.join().unwrap_or_else(|_| Err(lost_errors()));
      Ok::<_, std::io::Error>((output?, errors?))
    })?;
    self.written(output, errors)
  }

  fn written(&self, output: Vec<u8>, errors: Vec<u8>) -> Result<Reply, Failure> {
    let status = self.ended()?;
    Ok(Reply { numbers: vec![0, code(status)], texts: vec![text(output)?, text(errors)?], bytes: Vec::new() })
  }

  /// Looks at it from time to time, so that another thread can end it.
  fn ended(&self) -> std::io::Result<ExitStatus> {
    let mut pause = Duration::from_micros(200);
    loop {
      if let Some(status) = self.child().try_wait()? {
        return Ok(status);
      }
      std::thread::sleep(pause);
      pause = (pause * 2).min(LOOK);
    }
  }

  /// Does nothing if it has already ended.
  pub fn kill(&self) -> std::io::Result<()> {
    let mut child = self.child();
    if child.try_wait()?.is_none() {
      child.kill()?;
      child.wait()?;
    }
    Ok(())
  }
}

fn lost_errors() -> std::io::Error {
  std::io::Error::other("Cannot read the errors")
}

fn write(input: Option<ChildStdin>, bytes: &[u8]) {
  peak_sys::signal::block_pipe();
  // A process can end without reading it all.
  let _ = input.map(|mut input| input.write_all(bytes));
}

fn read(stream: Option<impl Read>) -> std::io::Result<Vec<u8>> {
  let mut bytes = Vec::new();
  if let Some(mut stream) = stream {
    stream.read_to_end(&mut bytes)?;
  }
  Ok(bytes)
}

/// A signal gives 128 and its number, as in a shell.
fn code(status: ExitStatus) -> i64 {
  #[cfg(unix)]
  if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
    return 128 + i64::from(signal);
  }
  status.code().map_or(1, i64::from)
}

/// The library of Rust stops with other names.
pub fn is_variable(name: &str) -> bool {
  !name.is_empty() && !name.contains(['=', '\0'])
}
