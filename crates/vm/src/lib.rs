//! Runs verified programs. Calls and blocks do not use the Rust stack.

mod decode;
mod exec;
mod heap;
mod io;
mod machine;
mod op;
mod parallel;
mod value;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use peak_bytecode::program::TestEvent;
use peak_bytecode::verify::Verified;

use exec::tasks::Clock;
use machine::Machine;
use parallel::launch::{Attention, Link};
use parallel::runtime::{Ending, Runtime};
use peak_host::Host;

pub use io::{Io, Line, StdIo, read_line_from};

/// Calls that a trace keeps.
pub const MAX_TRACE: usize = 5;

/// Where a program stopped, with the innermost calls first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trace {
  /// Offset of the instruction in the code.
  pub offset: usize,
  /// Offsets of the calls, at most `MAX_TRACE`.
  pub calls: Vec<usize>,
  /// Includes the calls that do not fit.
  pub call_count: usize,
  /// What a failed assert compared, or empty. `None` after other errors.
  pub detail: Option<Vec<u8>>,
  /// The last one of a test.
  pub event: TestEvent,
  /// Name of the current case of a test.
  pub title: Vec<u8>,
}

/// A runtime error. The texts are bytes because a program can put its input in
/// them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stop {
  pub message: Vec<u8>,
  pub trace: Trace,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestOutcome {
  pub failure: Option<Vec<u8>>,
  pub trace: Trace,
  /// Someone asked the program to leave, and it did.
  pub left: bool,
  /// What the main code returned.
  pub status: u8,
}

/// Gives a value that changes when someone asks the program to leave.
pub type Listen = fn() -> &'static AtomicBool;

/// How a program ended without an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
  Done(u8),
  /// It closed what it had open, because someone asked it to leave.
  Left,
}

/// Runs a program. It stops soon after another thread sets `interrupted`.
pub fn run(program: &Verified, io: &mut dyn Io, interrupted: &AtomicBool) -> Result<(), Stop> {
  ended(start(program, (u32::MAX, 0), Clock::real(), io, interrupted, None)).map(|_| ())
}

/// Runs a program that can be asked to leave. It only listens if it has
/// something to close then.
pub fn run_closing(
  program: &Verified,
  io: &mut dyn Io,
  listen: Listen,
  arguments: Vec<String>,
) -> Result<End, Stop> {
  let asks = Some((listen, arguments));
  ended(start(program, (u32::MAX, 0), Clock::real(), io, &AtomicBool::new(false), asks))
}

fn ended(outcome: TestOutcome) -> Result<End, Stop> {
  match outcome.failure {
    Some(message) => Err(Stop { message, trace: outcome.trace }),
    None => Ok(if outcome.left { End::Left } else { End::Done(outcome.status) }),
  }
}

/// Runs the code before a test and then the test. Only a test with cases uses
/// their number. Its clock jumps to the next time that a task waits for.
pub fn run_test(
  program: &Verified,
  test: u32,
  case: u32,
  io: &mut dyn Io,
  interrupted: &AtomicBool,
) -> TestOutcome {
  start(program, (test, case), Clock::False(0), io, interrupted, None)
}

fn start(
  program: &Verified,
  test: (u32, u32),
  clock: Clock,
  io: &mut dyn Io,
  interrupted: &AtomicBool,
  asks: Option<(Listen, Vec<String>)>,
) -> TestOutcome {
  let mut code = match decode::decode(program) {
    Ok(code) => code,
    Err(message) => {
      let failure = Some(std::format!("Internal error: {message}").into_bytes());
      return TestOutcome { failure, trace: Trace::default(), left: false, status: 0 };
    }
  };
  if let Err((offset, reason)) = code.link() {
    let trace = Trace { offset: offset as usize, ..Trace::default() };
    return TestOutcome { failure: Some(reason.into_bytes()), trace, left: false, status: 0 };
  }
  let attention = Attention::Main(interrupted);
  let globals = program.globals().len();
  let closes = code.ops.iter().any(|op| matches!(op, op::Op::AwaitOpen | op::Op::Hold));
  let launches = code.ops.iter().any(|op| matches!(op, op::Op::Launch(_) | op::Op::Cell(_)));
  let runtime = launches.then(|| Arc::new(Runtime::new(program.program(), matches!(clock, Clock::False(_)))));
  let clock = runtime.as_ref().map_or(clock, |runtime| Clock::Shared(Arc::clone(&runtime.time)));
  let mut machine = Machine::new(&code, globals, Box::new(io), attention, test, clock);
  if let Some((listen, arguments)) = asks {
    machine.tasks.leave = closes.then(listen);
    machine.tasks.host = Box::new(Host::new(arguments));
  }
  let Some(runtime) = runtime else { return machine.run() };
  machine.link = Some(Box::new(Link::main(Arc::clone(&runtime))));
  machine.ring_when_ready();
  std::thread::scope(|scope| {
    let _ending = Ending(&runtime);
    scope.spawn(|| runtime.watch(scope));
    machine.run()
  })
}
