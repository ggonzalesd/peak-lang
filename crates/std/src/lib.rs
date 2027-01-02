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

/// The source of a module, or of a file that only its module can import.
pub fn source(name: &str) -> Option<&'static str> {
  Some(match name {
    "peak/router" => include_str!("../../../libs/peak/router/index.peak"),
    "peak/router/client.peak" => include_str!("../../../libs/peak/router/client.peak"),
    "peak/router/context.peak" => include_str!("../../../libs/peak/router/context.peak"),
    "peak/router/middleware.peak" => include_str!("../../../libs/peak/router/middleware.peak"),
    "peak/router/response.peak" => include_str!("../../../libs/peak/router/response.peak"),
    "peak/router/router.peak" => include_str!("../../../libs/peak/router/router.peak"),
    "peak/router/tree.peak" => include_str!("../../../libs/peak/router/tree.peak"),
    "std/bytes" => include_str!("../../../libs/std/bytes/index.peak"),
    "std/check" => include_str!("../../../libs/std/check/index.peak"),
    "std/collections" => include_str!("../../../libs/std/collections/index.peak"),
    "std/csv" => include_str!("../../../libs/std/csv/index.peak"),
    "std/data" => include_str!("../../../libs/std/data/index.peak"),
    "std/derive" => include_str!("../../../libs/std/derive/index.peak"),
    "std/encoding" => include_str!("../../../libs/std/encoding/index.peak"),
    "std/fs" => include_str!("../../../libs/std/fs/index.peak"),
    "std/http" => include_str!("../../../libs/std/http/index.peak"),
    "std/json" => include_str!("../../../libs/std/json/index.peak"),
    "std/log" => include_str!("../../../libs/std/log/index.peak"),
    "std/math" => include_str!("../../../libs/std/math/index.peak"),
    "std/net" => include_str!("../../../libs/std/net/index.peak"),
    "std/path" => include_str!("../../../libs/std/path/index.peak"),
    "std/prelude" => include_str!("../../../libs/std/prelude/index.peak"),
    "std/process" => include_str!("../../../libs/std/process/index.peak"),
    "std/random" => include_str!("../../../libs/std/random/index.peak"),
    "std/sync" => include_str!("../../../libs/std/sync/index.peak"),
    "std/task" => include_str!("../../../libs/std/task/index.peak"),
    "std/time" => include_str!("../../../libs/std/time/index.peak"),
    "std/tls" => include_str!("../../../libs/std/tls/index.peak"),
    "std/toml" => include_str!("../../../libs/std/toml/index.peak"),
    "std/url" => include_str!("../../../libs/std/url/index.peak"),
    _ => return None,
  })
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
