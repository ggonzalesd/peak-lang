//! Number types and the functions of std that work with them.

/// A value on the stack. An f32 is a double rounded after every operation. A
/// u64 keeps its bits in an i64, and a float too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Number(pub i64);

impl Number {
  pub fn from_real(value: f64) -> Self {
    Self(value.to_bits().cast_signed())
  }

  pub fn real(self) -> f64 {
    f64::from_bits(self.0.cast_unsigned())
  }
}
