//! Unsigned integers of 256 bits. A product of two coefficients needs them.

/// From the least significant part.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Wide([u64; 4]);

/// The most digits of a power of ten in a u64.
const STEP: u32 = 19;

impl Wide {
  pub fn new(value: u128) -> Self {
    Self([value as u64, (value >> 64) as u64, 0, 0])
  }

  pub fn is_zero(self) -> bool {
    self.0 == [0; 4]
  }

  /// None if it needs more than 128 bits.
  pub fn narrow(self) -> Option<u128> {
    let [low, high, 0, 0] = self.0 else { return None };
    Some(u128::from(high) << 64 | u128::from(low))
  }

  pub fn product(left: u128, right: u128) -> Self {
    let mut result = Self::new(left);
    let high = result.times(right_half(right, 64));
    result = result.times(right_half(right, 0));
    let [a, b, c, _] = high.0;
    result.plus(Self([0, a, b, c]))
  }

  /// The values of this module never need more than 256 bits.
  fn times(self, factor: u64) -> Self {
    let mut carry = 0u128;
    Self(self.0.map(|part| {
      let value = u128::from(part) * u128::from(factor) + carry;
      carry = value >> 64;
      value as u64
    }))
  }

  pub fn plus(self, other: Self) -> Self {
    let mut carry = false;
    let mut result = self.0;
    for (part, added) in result.iter_mut().zip(other.0) {
      let (sum, first) = part.overflowing_add(added);
      let (sum, second) = sum.overflowing_add(u64::from(carry));
      *part = sum;
      carry = first || second;
    }
    Self(result)
  }

  /// The other one must not be larger.
  pub fn minus(self, other: Self) -> Self {
    let mut borrow = false;
    let mut result = self.0;
    for (part, removed) in result.iter_mut().zip(other.0) {
      let (rest, first) = part.overflowing_sub(removed);
      let (rest, second) = rest.overflowing_sub(u64::from(borrow));
      *part = rest;
      borrow = first || second;
    }
    Self(result)
  }

  pub fn shifted(mut self, mut digits: u32) -> Self {
    while digits > 0 {
      let step = digits.min(STEP);
      self = self.times(10u64.pow(step));
      digits -= step;
    }
    self
  }

  /// Without its last digits.
  pub fn without(mut self, mut digits: u32) -> Self {
    while digits > 0 && !self.is_zero() {
      let step = digits.min(STEP);
      self = self.split(10u64.pow(step)).0;
      digits -= step;
    }
    self
  }

  /// The quotient and the rest of a divisor that is not zero.
  pub fn split(self, divisor: u64) -> (Self, u64) {
    let divisor = u128::from(divisor.max(1));
    let mut rest = 0u128;
    let mut result = self.0;
    for part in result.iter_mut().rev() {
      let value = rest << 64 | u128::from(*part);
      *part = (value / divisor) as u64;
      rest = value % divisor;
    }
    (Self(result), rest as u64)
  }

  /// The quotient and the rest. The divisor is not zero and has 127 bits at
  /// most, so the rest never loses a bit.
  pub fn divided(self, divisor: u128) -> (Self, u128) {
    if let Some(value) = self.narrow() {
      return (Self::new(value / divisor.max(1)), value % divisor.max(1));
    }
    let mut rest = 0u128;
    let mut result = self.0;
    for part in result.iter_mut().rev() {
      let mut quotient = 0;
      for bit in (0..64).rev() {
        rest = rest << 1 | u128::from(*part >> bit & 1);
        quotient <<= 1;
        if rest >= divisor {
          rest -= divisor;
          quotient |= 1;
        }
      }
      *part = quotient;
    }
    (Self(result), rest)
  }

  pub fn digits(mut self) -> u32 {
    let mut count = 0;
    loop {
      if let Some(value) = self.narrow() {
        return count + value.checked_ilog10().map_or(0, |digits| digits + 1);
      }
      self = self.split(10u64.pow(STEP)).0;
      count += STEP;
    }
  }
}

impl Ord for Wide {
  fn cmp(&self, other: &Self) -> std::cmp::Ordering {
    self.0.iter().rev().cmp(other.0.iter().rev())
  }
}

impl PartialOrd for Wide {
  fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
    Some(self.cmp(other))
  }
}

fn right_half(value: u128, shift: u32) -> u64 {
  (value >> shift) as u64
}
