//! Native functions of std/bytes: the bits of a float.

use peak_bytecode::number::Number;
use peak_bytecode::program::{Native, types};

fn first(arguments: &[Number]) -> Number {
  arguments.first().copied().unwrap_or_default()
}

/// A float is already its bits.
fn same(arguments: &[Number]) -> Number {
  first(arguments)
}

fn to_bits_32(arguments: &[Number]) -> Number {
  Number(i64::from((first(arguments).real() as f32).to_bits()))
}

fn from_bits_32(arguments: &[Number]) -> Number {
  Number::from_real(f64::from(f32::from_bits(first(arguments).0 as u32)))
}

const INTEGER: &[peak_bytecode::program::Type] = &[types::INTEGER];
const FLOAT: &[peak_bytecode::program::Type] = &[types::F64];

pub const NATIVES: &[Native] = &[
  Native { name: "std/bytes.to_bits_64", parameters: FLOAT, result: types::INTEGER, call: same },
  Native { name: "std/bytes.from_bits_64", parameters: INTEGER, result: types::F64, call: same },
  Native { name: "std/bytes.to_bits_32", parameters: FLOAT, result: types::INTEGER, call: to_bits_32 },
  Native { name: "std/bytes.from_bits_32", parameters: INTEGER, result: types::F64, call: from_bits_32 },
];

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn floats_keep_their_bits() {
    let half = Number::from_real(0.5);
    assert_eq!(to_bits_32(&[half]), Number(0x3f00_0000));
    assert_eq!(from_bits_32(&[Number(0x3f00_0000)]), half);
    assert_eq!(same(&[half]), Number(0x3fe0_0000_0000_0000));
  }
}
