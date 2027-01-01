//! The signals of the process.

use std::sync::atomic::{AtomicBool, Ordering};

/// Someone asked the program to end.
static LEAVE: AtomicBool = AtomicBool::new(false);

/// Lets a closed pipe end the process, as it does with a C program. Rust
/// ignores SIGPIPE, which turns it into write errors.
#[cfg(unix)]
pub fn restore_pipe() {
  #![expect(unsafe_code, reason = "only the C library changes what a signal does")]
  use std::ffi::c_int;

  const SIGPIPE: c_int = 13;
  const DEFAULT: usize = 0;

  unsafe extern "C" {
    fn signal(number: c_int, handler: usize) -> usize;
  }

  // SAFETY: SIG_DFL is a valid handler for SIGPIPE, which has the number 13 in
  // Linux, macOS and the BSDs. It runs no code of this program.
  unsafe { signal(SIGPIPE, DEFAULT) };
}

#[cfg(not(unix))]
pub fn restore_pipe() {}

/// From now on the first Ctrl+C only changes the value that this returns. The
/// second one ends the process.
#[cfg(unix)]
pub fn listen() -> &'static AtomicBool {
  #![expect(unsafe_code, reason = "only the C library changes what a signal does")]
  // SAFETY: the handler only uses an atomic and `signal`, which are safe there.
  unsafe { interrupt::signal(interrupt::SIGINT, interrupt::ask as *const () as usize) };
  &LEAVE
}

/// Ends the process as Ctrl+C does, so that a shell knows it.
#[cfg(unix)]
pub fn end_interrupted() {
  #![expect(unsafe_code, reason = "only the C library sends a signal to itself")]
  // SAFETY: both only take numbers, and the handler is the one of the system.
  unsafe {
    interrupt::signal(interrupt::SIGINT, 0);
    interrupt::raise(interrupt::SIGINT);
  }
}

#[cfg(unix)]
mod interrupt {
  #![expect(unsafe_code, reason = "the C library calls the handler")]
  use std::ffi::c_int;

  pub const SIGINT: c_int = 2;

  unsafe extern "C" {
    pub fn signal(number: c_int, handler: usize) -> usize;
    pub fn raise(number: c_int) -> c_int;
  }

  pub extern "C" fn ask(number: c_int) {
    super::LEAVE.store(true, super::Ordering::Relaxed);
    // SAFETY: a handler can call `signal`, and zero is the action of the system.
    unsafe { signal(number, 0) };
  }
}

#[cfg(not(unix))]
pub fn listen() -> &'static AtomicBool {
  LEAVE.store(false, Ordering::Relaxed);
  &LEAVE
}

#[cfg(not(unix))]
pub fn end_interrupted() {}

/// A write to a closed pipe gives an error in this thread, and does not end the
/// process.
#[cfg(unix)]
pub fn block_pipe() {
  #![expect(unsafe_code, reason = "only the C library changes the signals of a thread")]
  use std::ffi::c_int;

  /// Larger than the one of any system.
  #[repr(C, align(8))]
  struct Set([u8; 128]);

  #[cfg(target_os = "linux")]
  const BLOCK: c_int = 0;
  #[cfg(not(target_os = "linux"))]
  const BLOCK: c_int = 1;
  const SIGPIPE: c_int = 13;

  unsafe extern "C" {
    fn sigemptyset(set: *mut Set) -> c_int;
    fn sigaddset(set: *mut Set, number: c_int) -> c_int;
    fn pthread_sigmask(how: c_int, set: *const Set, old: *mut Set) -> c_int;
  }

  let mut set = Set([0; 128]);
  // SAFETY: the set is valid and has room for the one of the system, and a
  // null pointer means that nobody wants the old one.
  unsafe {
    sigemptyset(&mut set);
    sigaddset(&mut set, SIGPIPE);
    pthread_sigmask(BLOCK, &set, std::ptr::null_mut());
  }
}

#[cfg(not(unix))]
pub fn block_pipe() {}
