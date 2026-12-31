//! Runs a .peakc file as `peak file.peakc` does, to compare with it.

use std::io::Write;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use peak_bytecode::program::Program;
use peak_bytecode::verify::{Verified, verify};
use peak_vm::{StdIo, Stop, run};

/// The C code prints paths as C strings: up to 4095 bytes, or up to a zero.
fn c_text(path: &[u8]) -> &[u8] {
  path.split(|&byte| byte == 0).next().unwrap_or_default().chunks(4095).next().unwrap_or_default()
}

fn report(path: &str, verified: &Verified, stop: &Stop) -> Vec<u8> {
  let mut out = Vec::new();
  let program = verified.program();
  let trace = &stop.trace;
  let message = &stop.message;
  let Some(at) = program.find_position(trace.offset) else {
    let start = format!("{path}: runtime error (byte {}): ", trace.offset);
    return [start.as_bytes(), message, b"\n"].concat();
  };
  let kind: &[u8] = if trace.detail.is_some() { b"assert failed" } else { b"runtime error" };
  let separator: &[u8] = if message.is_empty() { b"" } else { b": " };
  out.extend_from_slice(c_text(at.path));
  out.extend_from_slice(format!(":{}:{}: ", at.line, at.column).as_bytes());
  for part in [kind, separator, message, b"\n"] {
    out.extend_from_slice(part);
  }
  if let Some(detail) = trace.detail.as_ref().filter(|detail| !detail.is_empty()) {
    out.extend_from_slice(detail);
    out.push(b'\n');
  }
  for &call in &trace.calls {
    if let Some(at) = program.find_position(call) {
      out.extend_from_slice(b"  called from ");
      out.extend_from_slice(c_text(at.path));
      out.extend_from_slice(format!(":{}:{}\n", at.line, at.column).as_bytes());
    }
  }
  if trace.call_count > trace.calls.len() {
    let more = trace.call_count - trace.calls.len();
    out.extend_from_slice(format!("  and {more} more calls\n").as_bytes());
  }
  out
}

fn main() -> ExitCode {
  let Some(path) = std::env::args().nth(1) else {
    eprintln!("usage: run <file.peakc>");
    return ExitCode::from(2);
  };
  let fail = |message: &[u8]| {
    let _ = std::io::stderr().write_all(message);
    ExitCode::FAILURE
  };
  let Ok(bytes) = std::fs::read(&path) else {
    return fail(format!("{path}: I/O: Cannot open input file\n").as_bytes());
  };
  let program = match Program::load(&bytes) {
    Ok(program) => program,
    Err(error) => return fail(format!("{path}: bytecode: {error}\n").as_bytes()),
  };
  let verified = match verify(program, peak_std::find_native) {
    Ok(verified) => verified,
    Err(error) => {
      let message = format!("{path}: verify (byte {}): {}\n", error.offset, error.message);
      return fail(message.as_bytes());
    }
  };
  match run(&verified, &mut StdIo::new(), &AtomicBool::new(false)) {
    Ok(()) => ExitCode::SUCCESS,
    Err(stop) => fail(&report(&path, &verified, &stop)),
  }
}
