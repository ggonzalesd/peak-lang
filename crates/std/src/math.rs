//! Native functions of std/math. Each takes floats and returns a float, so
//! the results are the same as the C libm calls. Only cbrt is more exact.

use peak_bytecode::number::Number;
use peak_bytecode::program::{Native, Type, types};

/// The float argument at `index`. The verifier checks the count, and a native
/// function cannot return an error, so a missing argument reads as zero.
fn real(arguments: &[Number], index: usize) -> f64 {
  arguments.get(index).map_or(0.0, |number| number.real())
}

fn one(arguments: &[Number], function: fn(f64) -> f64) -> Number {
  Number::from_real(function(real(arguments, 0)))
}

fn two(arguments: &[Number], function: fn(f64, f64) -> f64) -> Number {
  Number::from_real(function(real(arguments, 0), real(arguments, 1)))
}

fn sqrt(arguments: &[Number]) -> Number {
  one(arguments, f64::sqrt)
}

fn cbrt(arguments: &[Number]) -> Number {
  one(arguments, f64::cbrt)
}

fn exp(arguments: &[Number]) -> Number {
  one(arguments, f64::exp)
}

fn ln(arguments: &[Number]) -> Number {
  one(arguments, f64::ln)
}

fn log2(arguments: &[Number]) -> Number {
  one(arguments, f64::log2)
}

fn log10(arguments: &[Number]) -> Number {
  one(arguments, f64::log10)
}

fn sin(arguments: &[Number]) -> Number {
  one(arguments, f64::sin)
}

fn cos(arguments: &[Number]) -> Number {
  one(arguments, f64::cos)
}

fn tan(arguments: &[Number]) -> Number {
  one(arguments, f64::tan)
}

fn asin(arguments: &[Number]) -> Number {
  one(arguments, f64::asin)
}

fn acos(arguments: &[Number]) -> Number {
  one(arguments, f64::acos)
}

fn atan(arguments: &[Number]) -> Number {
  one(arguments, f64::atan)
}

fn floor(arguments: &[Number]) -> Number {
  one(arguments, f64::floor)
}

fn ceil(arguments: &[Number]) -> Number {
  one(arguments, f64::ceil)
}

fn trunc(arguments: &[Number]) -> Number {
  one(arguments, f64::trunc)
}

/// Halves go away from zero, as in the C `round`.
fn round(arguments: &[Number]) -> Number {
  one(arguments, f64::round)
}

fn pow(arguments: &[Number]) -> Number {
  two(arguments, f64::powf)
}

fn hypot(arguments: &[Number]) -> Number {
  two(arguments, f64::hypot)
}

/// Takes y first, as the C `atan2` does.
fn atan2(arguments: &[Number]) -> Number {
  two(arguments, f64::atan2)
}

const FLOAT: &[Type] = &[types::F64];
const FLOATS: &[Type] = &[types::F64, types::F64];

pub const NATIVES: &[Native] = &[
  Native { name: "std/math.sqrt", parameters: FLOAT, result: types::F64, call: sqrt },
  Native { name: "std/math.cbrt", parameters: FLOAT, result: types::F64, call: cbrt },
  Native { name: "std/math.exp", parameters: FLOAT, result: types::F64, call: exp },
  Native { name: "std/math.ln", parameters: FLOAT, result: types::F64, call: ln },
  Native { name: "std/math.log2", parameters: FLOAT, result: types::F64, call: log2 },
  Native { name: "std/math.log10", parameters: FLOAT, result: types::F64, call: log10 },
  Native { name: "std/math.sin", parameters: FLOAT, result: types::F64, call: sin },
  Native { name: "std/math.cos", parameters: FLOAT, result: types::F64, call: cos },
  Native { name: "std/math.tan", parameters: FLOAT, result: types::F64, call: tan },
  Native { name: "std/math.asin", parameters: FLOAT, result: types::F64, call: asin },
  Native { name: "std/math.acos", parameters: FLOAT, result: types::F64, call: acos },
  Native { name: "std/math.atan", parameters: FLOAT, result: types::F64, call: atan },
  Native { name: "std/math.floor", parameters: FLOAT, result: types::F64, call: floor },
  Native { name: "std/math.ceil", parameters: FLOAT, result: types::F64, call: ceil },
  Native { name: "std/math.trunc", parameters: FLOAT, result: types::F64, call: trunc },
  Native { name: "std/math.round", parameters: FLOAT, result: types::F64, call: round },
  Native { name: "std/math.pow", parameters: FLOATS, result: types::F64, call: pow },
  Native { name: "std/math.hypot", parameters: FLOATS, result: types::F64, call: hypot },
  Native { name: "std/math.atan2", parameters: FLOATS, result: types::F64, call: atan2 },
];

#[cfg(test)]
mod tests {
  use super::*;

  fn call(native: &Native, arguments: &[f64]) -> f64 {
    let numbers: Vec<Number> = arguments.iter().map(|&value| Number::from_real(value)).collect();
    (native.call)(&numbers).real()
  }

  fn find(name: &str) -> &'static Native {
    NATIVES.iter().find(|native| native.name == name).expect("test native exists")
  }

  #[test]
  fn round_goes_away_from_zero() {
    let round = find("std/math.round");
    assert_eq!(call(round, &[-2.5]), -3.0);
    assert_eq!(call(round, &[2.5]), 3.0);
    assert_eq!(call(round, &[0.49999999999999994]), 0.0);
  }

  #[test]
  fn edge_values_follow_ieee() {
    assert!(call(find("std/math.sqrt"), &[-1.0]).is_nan());
    assert_eq!(call(find("std/math.ln"), &[0.0]), f64::NEG_INFINITY);
    assert_eq!(call(find("std/math.pow"), &[0.0, -1.0]), f64::INFINITY);
    assert_eq!(call(find("std/math.atan2"), &[0.0, -0.0]), std::f64::consts::PI);
  }

  #[test]
  fn two_argument_order_is_kept() {
    assert_eq!(call(find("std/math.pow"), &[2.0, 10.0]), 1024.0);
    assert_eq!(call(find("std/math.hypot"), &[3.0, 4.0]), 5.0);
    assert_eq!(call(find("std/math.atan2"), &[1.0, 0.0]), std::f64::consts::FRAC_PI_2);
  }

  #[test]
  fn cube_roots_are_exact() {
    for number in 1..1000 {
      let root = f64::from(number);
      assert_eq!(cbrt(&[Number::from_real(root * root * root)]).real(), root);
    }
  }
}
