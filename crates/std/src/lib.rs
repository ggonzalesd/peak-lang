//! The standard modules: their Peak source and their native functions.

pub mod bytes;
pub mod log;
pub mod math;
pub mod random;

use peak_bytecode::program::Native;

/// The modules that a program can import, without the prelude. The ones of
/// `std` are the core, and the ones of `peak` are made with them.
pub const MODULES: [&str; 25] = [
  "peak/router",
  "std/bytes",
  "std/check",
  "std/collections",
  "std/console",
  "std/csv",
  "std/data",
  "std/derive",
  "std/encoding",
  "std/fs",
  "std/http",
  "std/io",
  "std/json",
  "std/log",
  "std/math",
  "std/net",
  "std/path",
  "std/process",
  "std/random",
  "std/sync",
  "std/task",
  "std/time",
  "std/tls",
  "std/toml",
  "std/url",
];

/// Each module with its files: the one that programs import, and the ones that
/// only its module can import.
macro_rules! sources {
  ($($module:literal: $($file:literal)*;)*) => {
    /// The names that `source` knows: `std/http` and `std/http/request.peak`.
    pub const FILES: &[&str] = &[$($module, $(concat!($module, "/", $file, ".peak"),)*)*];

    /// The source of a module, or of one of its files.
    pub fn source(name: &str) -> Option<&'static str> {
      $(
        if name == $module {
          return Some(include_str!(concat!("../../../libs/", $module, "/index.peak")));
        }
        $(
          if name == concat!($module, "/", $file, ".peak") {
            return Some(include_str!(concat!("../../../libs/", $module, "/", $file, ".peak")));
          }
        )*
      )*
      None
    }
  };
}

sources! {
  "peak/router": "client" "context" "middleware" "response" "router" "tree";
  "std/bytes":;
  "std/check": "check" "problem" "rules";
  "std/collections": "deque" "map" "set" "type_map";
  "std/csv":;
  "std/data": "decode" "encode" "error" "key" "value";
  "std/derive":;
  "std/encoding":;
  "std/fs":;
  "std/http": "arriving" "body" "client" "connections" "errors" "event" "event_reader" "headers" "http" "limits" "part" "request" "response" "sending" "server" "to_url" "types" "wire";
  "std/json":;
  "std/log":;
  "std/math":;
  "std/net":;
  "std/path":;
  "std/prelude":;
  "std/process":;
  "std/random":;
  "std/sync": "atomic" "bridge" "cell" "channel" "mutex" "semaphore" "shared_list" "shared_map" "topic";
  "std/task":;
  "std/time":;
  "std/tls":;
  "std/toml": "dates" "numbers" "parser" "table" "text" "toml" "writer";
  "std/url": "query" "text" "url";
}

/// The documentation of what the language gives without any source, such as the
/// methods of lists. Nobody compiles it.
pub const GIVEN: &str = include_str!("../../../libs/std/given/index.peak");

/// Finds a native function by its full name, such as `std/math.sqrt`.
pub fn find_native(name: &str) -> Option<&'static Native> {
  math::NATIVES
    .iter()
    .chain(bytes::NATIVES)
    .chain(log::NATIVES)
    .chain(random::NATIVES)
    .find(|native| native.name == name)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn every_module_has_source() {
    for name in MODULES.iter().filter(|name| !matches!(**name, "std/console" | "std/io")) {
      assert!(source(name).is_some_and(|text| !text.is_empty()), "{name}");
    }
    assert!(source("std/missing").is_none());
  }

  #[test]
  fn natives_are_found_by_full_name() {
    let native = find_native("std/math.sqrt");
    assert!(native.is_some_and(|native| native.name == "std/math.sqrt"));
    assert!(find_native("std/math.sqr").is_none());
    assert!(find_native("math.sqrt").is_none());
  }
}
