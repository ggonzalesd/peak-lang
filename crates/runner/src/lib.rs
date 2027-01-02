//! Runs a program without the compiler. `peak build` makes an executable with
//! a copy of `peak-runner`, and the program goes at its end.

pub mod bundle;
pub mod console;
pub mod output;
mod run;

pub use run::{execute, run_bundled};
