//! The signals of the process.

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
