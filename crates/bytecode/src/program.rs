//! A program in memory. A file has the same bytes after its header.

mod file;

use crate::number::Number;

/// Number of a type in the bytecode. Integers are i64. The numbers from
/// `FIRST_ENUM` are in the table of types of the program.
pub type Type = u32;

pub mod types {
  use super::Type;

  pub const EMPTY: Type = 0;
  pub const INTEGER: Type = 1;
  pub const TEXT: Type = 2;
  pub const BOOLEAN: Type = 3;
  pub const I8: Type = 4;
  pub const I16: Type = 5;
  pub const I32: Type = 6;
  pub const U8: Type = 7;
  pub const U16: Type = 8;
  pub const U32: Type = 9;
  pub const U64: Type = 10;
  pub const F32: Type = 11;
  pub const F64: Type = 12;
  pub const CHAR: Type = 13;
  pub const VOID: Type = 31;
  pub const FIRST_ENUM: Type = 32;

  // Input, output and conversions refer to these enums of the prelude.
  pub const LINE_OPTION: Type = FIRST_ENUM;
  pub const IO_ERROR: Type = 33;
  pub const LINE_RESULT: Type = 34;
  pub const WRITE_RESULT: Type = 35;
  pub const CAST_ERROR: Type = 36;
  pub const PARSE_ERROR: Type = 37;
  pub const INDEX_ERROR: Type = 38;
}

/// A value has one tag byte for each enum inside another.
pub const MAX_TAGS: u32 = 8;
pub const MAX_MEMBERS: u32 = 255;
/// The code of the instruction that takes out the value of a variant. The
/// visible characters are all in use.
pub const PAYLOAD: u8 = 1;
pub const MAX_BLOCKS: u32 = 64;
pub const MAX_CALLS: usize = 2000;
pub const SUCCESS_TAG: u32 = 0;
pub const FAILURE_TAG: u32 = 1;

/// What a running test tells the runner. All but the first two end the
/// program.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TestEvent {
  #[default]
  Waiting,
  Started,
  Passed,
  Skipped,
  NoCase,
}

/// How a block that must stop started: assert.stops or assert.fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expectation {
  Stop,
  Error,
}

/// A function in Rust or C that a std module declares with `native fn`. For now
/// it only takes and returns numbers.
#[derive(Debug)]
pub struct Native {
  /// Module and function, as in std/math.sqrt.
  pub name: &'static str,
  pub parameters: &'static [Type],
  pub result: Type,
  pub call: fn(&[Number]) -> Number,
}

/// Finds a native function by its name. `peak-std` has the real one.
pub type FindNative = fn(&str) -> Option<&'static Native>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TestKind {
  #[default]
  Normal,
  Skip,
  Only,
  Todo,
  Failing,
  /// A describe.
  Group,
}

/// Only a program compiled with its tests has them.
#[derive(Clone, Debug, Default)]
pub struct Test {
  pub kind: TestKind,
  /// Number of groups around it.
  pub depth: u32,
  pub has_cases: bool,
  pub name: String,
  pub reason: Option<String>,
  pub stops: Option<String>,
  /// In milliseconds.
  pub timeout: Option<u32>,
}

/// A program that nobody checked yet. Only a verified one can run.
#[derive(Clone, Debug, Default)]
pub struct Program {
  /// Everything after the header and before the positions.
  pub code: Vec<u8>,
  /// Source positions of the instructions. Only error messages use them, so
  /// the verifier ignores them and reading one checks every byte.
  pub positions: Option<Vec<u8>>,
  /// Never stored in a file.
  pub tests: Vec<Test>,
}

/// Where an instruction comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourcePosition<'a> {
  /// The bytes of the file, which may not be UTF-8 in a damaged one.
  pub path: &'a [u8],
  pub line: u32,
  pub column: u32,
}
