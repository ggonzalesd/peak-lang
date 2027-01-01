//! The command line of Peak: its commands, diagnostics and test runner.

pub mod arguments;
mod commands;
pub mod console;
pub mod diagnostics;
mod help;
mod testing;

use std::ffi::OsString;
use std::thread;

pub use commands::run;
pub use peak_compiler as compile;

/// The exit status of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
  Success,
  /// Something failed.
  Failure,
  /// The command is not valid.
  Usage,
  /// A panic, which is a bug, or no memory for the thread.
  Crash,
  /// What the program returned.
  Program(u8),
}

impl From<Status> for std::process::ExitCode {
  fn from(status: Status) -> Self {
    Self::from(match status {
      Status::Success => 0,
      Status::Failure => 1,
      Status::Usage => 2,
      Status::Crash => 101,
      Status::Program(status) => status,
    })
  }
}

/// Runs on a thread that has the stack that reading a program needs. A panic
/// has already printed its message, and is never a success.
pub fn on_large_stack(work: impl FnOnce() -> Status + Send + 'static) -> Status {
  let thread = thread::Builder::new().stack_size(peak_syntax::STACK_SIZE).spawn(work);
  match thread {
    Ok(thread) => thread.join().unwrap_or(Status::Crash),
    Err(error) => {
      diagnostics::print_error(format_args!("peak: Cannot create a thread: {error}"));
      Status::Crash
    }
  }
}

/// The bytes of an argument.
fn bytes(argument: &OsString) -> &[u8] {
  argument.as_encoded_bytes()
}
