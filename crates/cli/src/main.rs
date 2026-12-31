//! The `peak` command.

use std::process::ExitCode;

fn main() -> ExitCode {
  peak_sys::signal::restore_pipe();
  let arguments: Vec<_> = std::env::args_os().skip(1).collect();
  peak_cli::on_large_stack(move || peak_cli::run(&arguments)).into()
}
