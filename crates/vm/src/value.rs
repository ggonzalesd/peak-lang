//! A value on the stack, in a variable or in an object.

use peak_bytecode::program::FAILURE_TAG;

/// What the other fields of a value mean.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
// Without padding, the compiler copies a value in three moves.
#[repr(u32)]
pub(crate) enum Kind {
  /// A number, a function without a record or nothing. Only a function has an
  /// `object` here, which is one more than its number.
  #[default]
  Plain,
  /// A bool, which prints as a word.
  Bool,
  /// `object` has the bytes.
  Text,
  /// `object` is a record, a list, a task or a cell. In a function it has the
  /// values that it keeps, and `bits` is `FUNCTION` plus its number.
  Record,
  /// A record on the field stack, from the position in `bits`.
  Local,
  Moved,
  Uninitialized,
}

const FUNCTION: i64 = 1 << 32;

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

  /// A function, with the record of the values that it keeps.
  pub fn function(number: u32, kept: Option<u32>) -> Self {
    let bits = i64::from(number);
    match kept {
      Some(object) => Self { bits: FUNCTION | bits, object, kind: Kind::Record, ..Self::default() },
      None => Self { bits, object: number.saturating_add(1), ..Self::default() },
    }
  }

  pub fn as_function(&self) -> Option<u32> {
    match self.kind {
      Kind::Plain if self.object != 0 => u32::try_from(self.bits).ok(),
      Kind::Record if self.bits & FUNCTION != 0 => u32::try_from(self.bits & !FUNCTION).ok(),
      _ => None,
    }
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
