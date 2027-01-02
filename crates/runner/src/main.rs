//! The start of every executable that `peak build` makes.

use std::process::ExitCode;

fn main() -> ExitCode {
  peak_sys::signal::restore_pipe();
  peak_runner::run_bundled(std::env::args_os().skip(1)).into()
}
