//! SIGALRM from setitimer, with a handler installed without SA_RESTART.
#![expect(unsafe_code, reason = "only the C library has timers and signal handlers")]

use std::ffi::c_int;
use std::io;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Signals belong to the process, so their state cannot be in a value.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);
/// The `pthread_t` of the thread that has the alarm, or zero.
static TARGET: AtomicUsize = AtomicUsize::new(0);

const SIGALRM: c_int = 14;
const ITIMER_REAL: c_int = 0;
/// How often the signal repeats after the limit, in microseconds. A read that
/// starts just after the first one is interrupted by the next.
const REPEAT: u32 = 100_000;

/// `struct sigaction` of glibc in x86_64 and aarch64. All zeros is an empty
/// mask and no flags.
#[cfg(target_os = "linux")]
#[repr(C)]
struct Action {
  handler: usize,
  mask: [u64; 16],
  flags: c_int,
  restorer: usize,
}

#[cfg(target_os = "linux")]
impl Action {
  fn new(handler: usize) -> Self {
    Self { handler, mask: [0; 16], flags: 0, restorer: 0 }
  }
}

/// `struct sigaction` of macOS.
#[cfg(target_os = "macos")]
#[repr(C)]
struct Action {
  handler: usize,
  mask: u32,
  flags: c_int,
}

#[cfg(target_os = "macos")]
impl Action {
  fn new(handler: usize) -> Self {
    Self { handler, mask: 0, flags: 0 }
  }
}

/// `suseconds_t`.
#[cfg(target_os = "linux")]
type Microseconds = i64;
#[cfg(target_os = "macos")]
type Microseconds = i32;

#[derive(Clone, Copy)]
#[repr(C)]
struct TimeValue {
  seconds: i64,
  microseconds: Microseconds,
}

#[repr(C)]
struct TimerValue {
  interval: TimeValue,
  value: TimeValue,
}

unsafe extern "C" {
  fn sigaction(number: c_int, action: *const Action, old: *mut Action) -> c_int;
  fn setitimer(which: c_int, value: *const TimerValue, old: *mut TimerValue) -> c_int;
  /// A `pthread_t` is an integer or a pointer of the size of usize.
  safe fn pthread_self() -> usize;
  fn pthread_kill(thread: usize, number: c_int) -> c_int;
}

/// Only does what is safe inside a signal handler: atomics, pthread_self and
/// pthread_kill. None of them changes errno.
extern "C" fn on_alarm(_: c_int) {
  INTERRUPTED.store(true, Ordering::Relaxed);
  let target = TARGET.load(Ordering::Relaxed);
  // The signal of a process can arrive at any of its threads.
  if target != 0 && target != pthread_self() {
    // SAFETY: TARGET is only set while its thread is alive, because the Alarm
    // cannot leave that thread and clears it when it is dropped.
    unsafe { pthread_kill(target, SIGALRM) };
  }
}

/// The time limit of one thread. Only one can exist at a time.
pub struct Alarm {
  /// Keeps the value in its thread.
  thread: PhantomData<*const ()>,
}

impl Alarm {
  /// Installs the handler for the current thread.
  pub fn install() -> io::Result<Self> {
    let free = TARGET.compare_exchange(0, pthread_self(), Ordering::Relaxed, Ordering::Relaxed);
    if free.is_err() {
      return Err(io::Error::other("there is another alarm"));
    }
    let alarm = Self { thread: PhantomData };
    let handler: extern "C" fn(c_int) = on_alarm;
    let action = Action::new(handler as usize);
    // SAFETY: the action has the layout of the system and lives during the
    // call. Its handler is async-signal-safe.
    if unsafe { sigaction(SIGALRM, &action, std::ptr::null_mut()) } != 0 {
      return Err(io::Error::last_os_error());
    }
    Ok(alarm)
  }

  /// Clears the flag and starts the limit. Zero is no limit.
  pub fn start(&mut self, milliseconds: u32) {
    INTERRUPTED.store(false, Ordering::Relaxed);
    let value = TimeValue {
      seconds: i64::from(milliseconds / 1000),
      microseconds: (milliseconds % 1000 * 1000) as Microseconds,
    };
    let repeat = if milliseconds == 0 { 0 } else { REPEAT };
    let interval = TimeValue { seconds: 0, microseconds: repeat as Microseconds };
    set(&TimerValue { interval, value });
  }

  /// Stops the limit. The flag keeps its value.
  pub fn stop(&mut self) {
    let zero = TimeValue { seconds: 0, microseconds: 0 };
    set(&TimerValue { interval: zero, value: zero });
  }

  /// True once the limit of the last start has passed.
  pub fn flag(&self) -> &'static AtomicBool {
    &INTERRUPTED
  }
}

impl Drop for Alarm {
  fn drop(&mut self) {
    self.stop();
    TARGET.store(0, Ordering::Relaxed);
  }
}

fn set(value: &TimerValue) {
  // SAFETY: the value has the layout of struct itimerval and lives during the
  // call. It cannot fail with a valid timer and microseconds below a second.
  unsafe { setitimer(ITIMER_REAL, value, std::ptr::null_mut()) };
}
