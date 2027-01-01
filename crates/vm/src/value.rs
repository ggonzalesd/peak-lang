//! A value on the stack, in a variable or in an object.

use peak_bytecode::program::FAILURE_TAG;

/// What the other fields of a value mean.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
// Without padding, the compiler copies a value in three moves.
#[repr(u32)]
pub(crate) enum Kind {
  /// A number, a function without a record or nothing.
  #[default]
  Plain,
  /// A bool, which prints as a word.
  Bool,
  /// `object` has the bytes.
  Text,
  /// `object` is a record, a list, a task or a cell. A function value also has
  /// its number in `bits`.
  Record,
  /// A record on the field stack, from the position in `bits`.
  Local,
  Moved,
  Uninitialized,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Value {
  /// The least significant byte holds the outermost variant.
  pub tags: u64,
  /// A float keeps its bits here.
  pub bits: i64,
  pub object: u32,
  pub kind: Kind,
}

impl Value {
  pub fn number(bits: i64) -> Self {
    Self { bits, ..Self::default() }
  }

  pub fn boolean(truth: bool) -> Self {
    Self { bits: i64::from(truth), kind: Kind::Bool, ..Self::default() }
  }

  pub fn text(object: u32) -> Self {
    Self { object, kind: Kind::Text, ..Self::default() }
  }

  pub fn record(object: u32) -> Self {
    Self { object, kind: Kind::Record, ..Self::default() }
  }

  pub fn kind_only(kind: Kind) -> Self {
    Self { kind, ..Self::default() }
  }

  /// None, or an error without a payload.
  pub fn none() -> Self {
    Self { tags: FAILURE_TAG.into(), ..Self::default() }
  }

  /// The variant around the current ones.
  pub fn wrapped(mut self, tag: u8) -> Self {
    self.tags = self.tags << 8 | u64::from(tag);
    self
  }

  /// The outermost variant, and the value inside it.
  pub fn unwrapped(mut self) -> (u8, Self) {
    let tag = self.tags as u8;
    self.tags >>= 8;
    (tag, self)
  }
}
