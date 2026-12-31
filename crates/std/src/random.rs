//! Native functions of std/random. The generator is SplitMix64: the state is a
//! number that Peak keeps, so the module needs no global state.

use peak_bytecode::number::Number;
use peak_bytecode::program::{Native, types};
use std::fs::File;
use std::io::Read;
use std::process;
use std::time::{SystemTime, UNIX_EPOCH};

/// The increment of SplitMix64, which is the golden ratio times 2^64.
const GOLDEN: u64 = 0x9e37_79b9_7f4a_7c15;

/// The argument at `index` as bits. The verifier checks the count, and a
/// native function cannot return an error, so a missing one reads as zero.
fn bits(arguments: &[Number], index: usize) -> u64 {
  arguments.get(index).map_or(0, |number| number.0.cast_unsigned())
}

fn number(bits: u64) -> Number {
  Number(bits.cast_signed())
}

/// Eight bytes from the system. Each call opens the device again: a buffer
/// would need global state, and `seed` runs once for each `Random::new`.
fn system_bytes() -> Option<u64> {
  let mut bytes = [0u8; 8];
  File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes)).ok()?;
  Some(u64::from_le_bytes(bytes))
}

/// A seed that is different each time. If the system has no source, the seed
/// comes from the time and the process id, as in the C.
fn seed(_arguments: &[Number]) -> Number {
  let seed = system_bytes().unwrap_or_else(|| {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs());
    seconds.wrapping_mul(1_000_003).wrapping_add(u64::from(process::id()))
  });
  number(seed)
}

/// Moves the state on by the golden increment.
fn advance(arguments: &[Number]) -> Number {
  number(bits(arguments, 0).wrapping_add(GOLDEN))
}

/// The output function of SplitMix64.
fn mix_bits(value: u64) -> u64 {
  let value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
  let value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
  value ^ (value >> 31)
}

fn mix(arguments: &[Number]) -> Number {
  number(mix_bits(bits(arguments, 0)))
}

/// The number of values from `low` up to `high`, which wraps for large spans.
fn distance(arguments: &[Number]) -> Number {
  number(bits(arguments, 1).wrapping_sub(bits(arguments, 0)))
}

/// `low` moved up by `distance`, wrapping around.
fn move_by(arguments: &[Number]) -> Number {
  number(bits(arguments, 0).wrapping_add(bits(arguments, 1)))
}

/// The state of a generator with the given seed.
fn start(arguments: &[Number]) -> Number {
  mix(arguments)
}

/// A float from 0 up to 1, using the 53 bits that a float holds.
fn unit(arguments: &[Number]) -> Number {
  let value = (bits(arguments, 0) >> 11) as f64;
  Number::from_real(value * (1.0 / 9_007_199_254_740_992.0))
}

pub const NATIVES: &[Native] = &[
  Native { name: "std/random.seed", parameters: &[], result: types::U64, call: seed },
  Native { name: "std/random.advance", parameters: &[types::U64], result: types::U64, call: advance },
  Native { name: "std/random.mix", parameters: &[types::U64], result: types::U64, call: mix },
  Native {
    name: "std/random.distance",
    parameters: &[types::INTEGER, types::INTEGER],
    result: types::U64,
    call: distance,
  },
  Native {
    name: "std/random.move_by",
    parameters: &[types::INTEGER, types::U64],
    result: types::INTEGER,
    call: move_by,
  },
  Native { name: "std/random.start", parameters: &[types::INTEGER], result: types::U64, call: start },
  Native { name: "std/random.unit", parameters: &[types::U64], result: types::F64, call: unit },
];

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn splitmix_matches_the_reference_value() {
    // The first output of SplitMix64 with seed 0.
    assert_eq!(mix_bits(GOLDEN), 0xE220_A839_7B1D_CDAF);
  }

  #[test]
  fn unit_is_below_one() {
    assert_eq!(unit(&[number(u64::MAX)]).real(), 1.0 - 1.0 / 9_007_199_254_740_992.0);
    assert_eq!(unit(&[number(0)]).real(), 0.0);
  }

  #[test]
  fn distance_and_move_round_trip() {
    let span = distance(&[Number(-5), Number(10)]);
    assert_eq!(span.0, 15);
    assert_eq!(move_by(&[Number(-5), span]).0, 10);
  }

  #[test]
  fn seed_is_not_constant() {
    assert_ne!(seed(&[]).0, seed(&[]).0);
  }
}
