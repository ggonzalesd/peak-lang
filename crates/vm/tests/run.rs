//! Programs written byte by byte: damaged bytecode that runs, and
//! the limits and events that a program can observe.

#![expect(clippy::expect_used, reason = "a failed expect fails the test")]

use std::sync::atomic::AtomicBool;

use peak_bytecode::program::{Program, TestEvent};
use peak_bytecode::verify::{Verified, verify};
use peak_vm::{Io, Line, Stop, TestOutcome, run, run_test};

/// Input from a list and output to a buffer, which can fail.
#[derive(Default)]
struct Memory {
  input: Vec<Line>,
  output: Vec<u8>,
  errors: Vec<u8>,
  broken: bool,
}

impl Io for Memory {
  fn read_line(&mut self, _limit: usize) -> Line {
    if self.input.is_empty() { Line::End } else { self.input.remove(0) }
  }

  fn write_out(&mut self, bytes: &[u8]) -> std::io::Result<()> {
    if self.broken {
      return Err(std::io::ErrorKind::BrokenPipe.into());
    }
    self.output.extend_from_slice(bytes);
    Ok(())
  }

  fn write_err(&mut self, bytes: &[u8]) -> std::io::Result<()> {
    self.errors.extend_from_slice(bytes);
    Ok(())
  }
}

fn load(code: &[u8]) -> Verified {
  let bytes = [b"PEK1", code].concat();
  let program = Program::load(&bytes).expect("the header is valid");
  verify(program, |_| None).expect("the program is valid")
}

/// Main code after empty tables of types, functions and globals.
fn main_code(code: &[u8]) -> Verified {
  load(&[b"\0\0\0", code].concat())
}

/// The types that input and output need, which are 32 to 35, and then main.
fn streams(code: &[u8]) -> Verified {
  let types = b"\x04q\x02\x02\0Q\x06\x02\x02\x02\x02\x02\x02d\x02\x20\x21d\x02\x1f\x21";
  load(&[&types[..], b"\0\0", code].concat())
}

fn stop(program: &Verified, io: &mut Memory) -> Option<Stop> {
  run(program, io, &AtomicBool::new(false)).err()
}

fn message(program: &Verified) -> (usize, String) {
  let stop = stop(program, &mut Memory::default()).expect("it stops");
  (stop.trace.offset, String::from_utf8_lossy(&stop.message).into_owned())
}

#[test]
fn errors_give_the_offset_of_the_instruction() {
  let division = (7, "Division by zero".to_string());
  assert_eq!(message(&main_code(b"N\x02N\0/D")), division);
  // A damaged position table does not change how it runs.
  let damaged = main_code(b"N\x02N\0/D\x05\x01\0\0\0PEKP");
  assert_eq!(message(&damaged), division);
  assert_eq!(damaged.program().find_position(7), None);
}

/// `T I <length> body 0`, an if without else.
fn when(body: &[u8]) -> Vec<u8> {
  [b"TI", &[body.len() as u8][..], body, b"\0"].concat()
}

/// A function without parameters that returns nothing, and main calls it.
fn recursion(body: &[u8]) -> Verified {
  let table = [b"\0\x01\0\x1f", &[body.len() as u8][..], body].concat();
  load(&[&table[..], b"\0C\0D"].concat())
}

#[test]
fn calls_have_a_limit() {
  let stop = stop(&recursion(b"C\0U"), &mut Memory::default()).expect("it stops");
  assert_eq!(stop.message, b"Call depth exceeded");
  assert_eq!((stop.trace.offset, stop.trace.call_count), (5, 2000));
  assert_eq!(stop.trace.calls, [5; 5]);
}

#[test]
fn regions_have_a_limit() {
  let mut body = b"C\0D".to_vec();
  for _ in 0..6 {
    body = when(&body);
  }
  body.extend_from_slice(b"nU");
  let stop = stop(&recursion(&body), &mut Memory::default()).expect("it stops");
  // Each call takes seven regions, so the limit is inside the call 1429.
  assert_eq!(stop.message, b"Call depth exceeded");
  assert_eq!(stop.trace.call_count, 1429);
}

#[test]
fn an_interruption_ends_a_loop() {
  let program = main_code(b"P\0");
  let stop = run(&program, &mut Memory::default(), &AtomicBool::new(true)).err();
  assert_eq!(stop.map(|stop| stop.message), Some(b"Interrupted".to_vec()));
}

#[test]
fn globals_start_without_a_value_and_moved_structs_are_gone() {
  let global = load(b"\0\0\x01\x01g\0D");
  assert_eq!(message(&global).1, "Uninitialized global variable");
  let moved = load(b"\x01R\0\0\0F\x20V\0t\0DL\0D");
  assert_eq!(message(&moved), (12, "Moved variable".to_string()));
}

/// `8 0 <length> body` after the text that the error must contain.
fn stops(expected: &[u8], body: &[u8]) -> Vec<u8> {
  [b"S", expected, b"\x00\x38\0", &[body.len() as u8][..], body].concat()
}

#[test]
fn a_block_that_must_stop() {
  let divides = b"N\x02N\0/D";
  assert!(stop(&main_code(&stops(b"by zero", divides)), &mut Memory::default()).is_none());

  let quiet = stop(&main_code(&stops(b"x", b"N\x02D")), &mut Memory::default()).expect("it stops");
  assert_eq!(quiet.message, b"it did not stop");
  assert_eq!(quiet.trace.detail.as_deref(), Some(&b"  expected: \"x\""[..]));
  assert_eq!(quiet.trace.offset, 6);

  let other = stop(&main_code(&stops(b"x", divides)), &mut Memory::default()).expect("it stops");
  assert_eq!(other.message, b"it stopped with another error");
  let detail = b"  expected: \"x\"\n  actual:   \"Division by zero\"";
  assert_eq!(other.trace.detail.as_deref(), Some(&detail[..]));

  // A failed assert goes through both blocks.
  let assert = stops(b"", &stops(b"", b"Sm\0Sd\x005"));
  let failed = stop(&main_code(&assert), &mut Memory::default()).expect("it stops");
  assert_eq!((failed.message, failed.trace.detail), (b"m".to_vec(), Some(b"d".to_vec())));
}

#[test]
fn printed_text_can_be_captured() {
  // print "a", capture the print of "b", then print what was captured.
  let program = streams(b"Sa\0WD9\x05Sb\0WDV\0L\0WD");
  let mut io = Memory::default();
  assert!(stop(&program, &mut io).is_none());
  assert_eq!(io.output, b"a\nb\n\n");
}

#[test]
fn a_failed_write_is_an_error_value() {
  let mut io = Memory { broken: true, ..Memory::default() };
  let stop = stop(&streams(b"Sa\0WuD"), &mut io).expect("it stops");
  assert_eq!(stop.message, b"Output error");
}

#[test]
fn lines_of_input() {
  let program = streams(b"ruuWDruuWDruD");
  let input = vec![Line::Text(b"one\xff".to_vec()), Line::Invalid];
  let mut io = Memory { input, ..Memory::default() };
  let stop = stop(&program, &mut io).expect("it stops");
  assert_eq!(io.output, b"one\xff\n");
  assert_eq!(stop.message, b"Invalid input or line too long");
}

fn test_outcome(program: &Verified, test: u32, case: u32) -> TestOutcome {
  run_test(program, test, case, &mut Memory::default(), &AtomicBool::new(false))
}

#[test]
fn a_test_reports_its_events() {
  // Test 0 sets a title, starts and passes if it is selected.
  let program = main_code(b"3\0\x01I\x0bSname\x0074\x014\x02\0");
  let passed = test_outcome(&program, 0, 0);
  assert_eq!((passed.failure, passed.trace.event), (None, TestEvent::Passed));
  assert_eq!(passed.trace.title, b"name");
  let other = test_outcome(&program, 1, 0);
  assert_eq!((other.failure, other.trace.event), (None, TestEvent::Waiting));
}
