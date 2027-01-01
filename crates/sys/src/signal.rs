//! The signals of the process.

use std::sync::atomic::{AtomicBool, Ordering};

/// Someone asked the program to end.
static LEAVE: AtomicBool = AtomicBool::new(false);

/// A signal that a program can wait for. The order is the one of `Signal` in
/// `std/process`.
pub const KINDS: usize = 5;

/// The system numbers of each one.
#[cfg(any(target_os = "linux", target_os = "android"))]
const NUMBERS: [i32; KINDS] = [2, 15, 1, 10, 12];
#[cfg(all(unix, not(any(target_os = "linux", target_os = "android"))))]
const NUMBERS: [i32; KINDS] = [2, 15, 1, 30, 31];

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

/// From now on the first Ctrl+C or SIGTERM only changes the value that this
/// returns. The second one ends the process.
#[cfg(unix)]
pub fn listen() -> &'static AtomicBool {
  #![expect(unsafe_code, reason = "only the C library changes what a signal does")]
  // SAFETY: the handler only uses atomics and `signal`, which are safe there.
  unsafe {
    interrupt::signal(interrupt::SIGINT, interrupt::handler());
    interrupt::signal(interrupt::SIGTERM, interrupt::handler());
  }
  interrupt::LISTENS.store(true, Ordering::Relaxed);
  &LEAVE
}

/// From now on `taken` gives this signal, and it has no other effect.
#[cfg(unix)]
pub fn watch(kind: usize) {
  #![expect(unsafe_code, reason = "only the C library changes what a signal does")]
  let (Some(number), Some(watched)) = (NUMBERS.get(kind), interrupt::WATCHED.get(kind)) else { return };
  watched.store(true, Ordering::Relaxed);
  // SAFETY: as in `listen`.
  let before = unsafe { interrupt::signal(*number, interrupt::handler()) };
  if let Some(place) = interrupt::BEFORE.get(kind) {
    place.store(before, Ordering::Relaxed);
  }
}

/// The signal does what it did before `watch`.
#[cfg(unix)]
pub fn unwatch(kind: usize) {
  #![expect(unsafe_code, reason = "only the C library changes what a signal does")]
  let (Some(&number), Some(watched)) = (NUMBERS.get(kind), interrupt::WATCHED.get(kind)) else { return };
  watched.store(false, Ordering::Relaxed);
  let ends = matches!(number, interrupt::SIGINT | interrupt::SIGTERM);
  if ends && interrupt::LISTENS.load(Ordering::Relaxed) {
    return;
  }
  let before = interrupt::BEFORE.get(kind).map_or(0, |place| place.load(Ordering::Relaxed));
  // SAFETY: this is the handler that the C library gave for this signal.
  unsafe { interrupt::signal(number, before) };
}

/// The next signal that came, in their order. Only one thread can call this at
/// a time.
#[cfg(unix)]
pub fn taken() -> Option<usize> {
  let at = interrupt::READ.load(Ordering::Relaxed);
  let found = interrupt::CAME_IN.get(at % interrupt::ROOM)?.swap(0, Ordering::Relaxed);
  let kind = usize::from(found).checked_sub(1)?;
  interrupt::READ.store(at.wrapping_add(1), Ordering::Relaxed);
  Some(kind)
}

#[cfg(not(unix))]
pub fn watch(_: usize) {}

#[cfg(not(unix))]
pub fn unwatch(_: usize) {}

#[cfg(not(unix))]
pub fn taken() -> Option<usize> {
  None
}

/// Ends the process as the signal that came does, so that a shell knows it.
#[cfg(unix)]
pub fn end_interrupted() {
  #![expect(unsafe_code, reason = "only the C library sends a signal to itself")]
  // SAFETY: both only take numbers, and the handler is the one of the system.
  unsafe {
    let number = interrupt::CAME.load(Ordering::Relaxed);
    interrupt::signal(number, 0);
    interrupt::raise(number);
  }
}

#[cfg(unix)]
mod interrupt {
  #![expect(unsafe_code, reason = "the C library calls the handler")]
  use std::ffi::c_int;
  use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicUsize, Ordering};

  use super::{KINDS, NUMBERS};

  pub const SIGINT: c_int = 2;
  /// What `kill`, Docker and systemd send.
  pub const SIGTERM: c_int = 15;

  pub static CAME: AtomicI32 = AtomicI32::new(SIGINT);

  /// `listen` was called.
  pub static LISTENS: AtomicBool = AtomicBool::new(false);
  /// The signals that came, from one. When there is no room, new ones take the
  /// place of the oldest.
  pub const ROOM: usize = 64;
  pub static CAME_IN: [AtomicU8; ROOM] = [const { AtomicU8::new(0) }; ROOM];
  pub static WRITTEN: AtomicUsize = AtomicUsize::new(0);
  pub static READ: AtomicUsize = AtomicUsize::new(0);
  /// The signals that the program waits for, and what each one did before.
  pub static WATCHED: [AtomicBool; KINDS] = [const { AtomicBool::new(false) }; KINDS];
  pub static BEFORE: [AtomicUsize; KINDS] = [const { AtomicUsize::new(0) }; KINDS];

  unsafe extern "C" {
    pub fn signal(number: c_int, handler: usize) -> usize;
    pub fn raise(number: c_int) -> c_int;
  }

  pub fn handler() -> usize {
    ask as *const () as usize
  }

  fn is_watched(number: c_int) -> bool {
    let mut watched = NUMBERS.iter().zip(&WATCHED);
    watched.any(|(&other, watched)| other == number && watched.load(Ordering::Relaxed))
  }

  extern "C" fn ask(number: c_int) {
    let kind = NUMBERS.iter().position(|&other| other == number).unwrap_or(0);
    if is_watched(number) {
      let at = WRITTEN.fetch_add(1, Ordering::Relaxed);
      if let Some(place) = CAME_IN.get(at % ROOM) {
        place.store(kind as u8 + 1, Ordering::Relaxed);
      }
      return;
    }
    CAME.store(number, Ordering::Relaxed);
    super::LEAVE.store(true, Ordering::Relaxed);
    for other in [SIGINT, SIGTERM] {
      if !is_watched(other) {
        // SAFETY: a handler can call `signal`, and zero is the action of the system.
        unsafe { signal(other, 0) };
      }
    }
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
