//! From the bytes of a program to its status.

use std::env;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write};
use std::sync::atomic::AtomicBool;

use peak_bytecode::program::Program;
use peak_bytecode::verify::{Verified, verify};
use peak_sys::library::provide;
use peak_sys::signal;
use peak_vm::{End, Stop};

use crate::bundle::{self, Bundle};
use crate::console::Console;
use crate::output::{Runtime, Stream, print_error, runtime_error};

const FAILURE: u8 = 1;

/// Runs a program with the signals and the streams of the process, and gives
/// its status.
pub fn execute(program: &Verified, arguments: Vec<String>, on_stop: impl FnOnce(&Stop)) -> u8 {
  let never = AtomicBool::new(false);
  match peak_vm::run_closing(program, &mut Console::new(&never), signal::listen, arguments) {
    Ok(End::Done(status)) => status,
    Ok(End::Left) => {
      signal::end_interrupted();
      FAILURE
    }
    Err(stop) => {
      let _ = io::stdout().flush();
      on_stop(&stop);
      FAILURE
    }
  }
}

/// Runs the program at the end of this executable.
pub fn run_bundled(arguments: impl Iterator<Item = OsString>) -> u8 {
  let fail = |name: &str, message: &str| {
    print_error(format_args!("{name}: {message}"));
    FAILURE
  };
  let opened = env::current_exe().and_then(File::open);
  let Ok(mut file) = opened else { return fail("peak", "Cannot read this executable") };
  let Bundle { manifest, program, libraries } = match bundle::read(&mut file) {
    Ok(Some(found)) => found,
    Ok(None) => return fail("peak-runner", "It has no program. 'peak build' makes an executable with one"),
    Err(problem) => return fail("peak", problem.message()),
  };
  let name = manifest.name.as_str();
  let program = match Program::load(&program) {
    Ok(program) => program,
    Err(message) => return fail(name, message),
  };
  let program = match verify(program, peak_std::find_native) {
    Ok(program) => program,
    Err(error) => return fail(name, &format!("verify (byte {}): {}", error.offset, error.message)),
  };
  for (library, bytes) in manifest.libraries.iter().zip(&libraries) {
    if let Err(error) = provide(&library.name, bytes) {
      return fail(name, &format!("Cannot open '{}': {error}", library.name));
    }
  }
  let arguments = arguments.map(|argument| argument.into_string().ok()).collect();
  let Some(arguments) = arguments else { return fail(name, "The arguments must be UTF-8") };
  execute(&program, arguments, |stop| {
    let error =
      Runtime { path: name, program: program.program(), trace: &stop.trace, message: &stop.message };
    // The source is not here, so there is no line to show.
    let text = runtime_error(&error, Stream::Errors.use_color(), |_, _, _| {});
    Stream::Errors.write(&text);
  })
}
