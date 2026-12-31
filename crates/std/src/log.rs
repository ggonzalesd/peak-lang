//! Native functions of std/log: the clock and the settings from the environment.

use peak_bytecode::number::Number;
use peak_bytecode::program::{Native, types};
use std::env;
use std::ffi::OsStr;
use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since 1970. Before 1970 it is negative, as in the C.
fn now(_arguments: &[Number]) -> Number {
  let nanos: i128 = match SystemTime::now().duration_since(UNIX_EPOCH) {
    Ok(elapsed) => elapsed.as_nanos() as i128,
    Err(before) => -(before.duration().as_nanos() as i128),
  };
  // Rounds down, which is what the C gets from seconds and nanoseconds.
  Number(nanos.div_euclid(1_000_000) as i64)
}

/// The local time of day in seconds, from milliseconds since 1970.
fn time_of_day(arguments: &[Number]) -> Number {
  let seconds = arguments.first().map_or(0, |number| number.0 / 1000);
  Number(peak_sys::clock::time_of_day(seconds).unwrap_or(0))
}

/// The position of the value of `variable` in `names`. It is `otherwise` if
/// the variable is unset or empty, and -1 if the value is not in the list.
fn choice(variable: &str, names: &[&str], otherwise: i64) -> i64 {
  match env::var_os(variable) {
    None => otherwise,
    Some(value) if value.is_empty() => otherwise,
    Some(value) => names
      .iter()
      .position(|name| OsStr::new(name) == value.as_os_str())
      .map_or(-1, |position| position as i64),
  }
}

fn chosen_level(_arguments: &[Number]) -> Number {
  Number(choice("PEAK_LOG", &["debug", "info", "warn", "error", "off"], 1))
}

fn chosen_format(_arguments: &[Number]) -> Number {
  Number(choice("PEAK_LOG_FORMAT", &["text", "json"], 0))
}

pub const NATIVES: &[Native] = &[
  Native { name: "std/log.now", parameters: &[], result: types::INTEGER, call: now },
  Native {
    name: "std/log.time_of_day",
    parameters: &[types::INTEGER],
    result: types::INTEGER,
    call: time_of_day,
  },
  Native { name: "std/log.chosen_level", parameters: &[], result: types::INTEGER, call: chosen_level },
  Native { name: "std/log.chosen_format", parameters: &[], result: types::INTEGER, call: chosen_format },
];

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn now_is_after_2020() {
    assert!(now(&[]).0 > 1_577_836_800_000);
  }

  #[test]
  fn choices_default_when_unset() {
    assert_eq!(choice("PEAK_LOG_TEST_UNSET_VARIABLE", &["debug"], 1), 1);
  }
}
