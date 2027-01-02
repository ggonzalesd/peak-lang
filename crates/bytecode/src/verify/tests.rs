//! Damaged bytecode that fails before it runs. The ones that run
//! are tests of peak-vm.

use super::*;

#[rustfmt::skip]
#[expect(clippy::octal_escapes, reason = "a zero byte and then a digit is meant")]
const CASES: &[(&str, &[u8], usize, &str)] = &[
  ("stack underflow", b"PEK1\0\0\0+", 3, "Stack underflow"),
  ("truncated operand", b"PEK1\0\0\0N", 3, "Truncated integer"),
  ("verify before printing", b"PEK1\x04q\x02\x02\0Q\x06\x02\x02\x02\x02\x02\x02d\x02 !d\x02\x1f!\0\0Swords\0WDL\x01", 32, "Uninitialized variable"),
  ("reject the previous bytecode version", b"PEK0", 0, "Unsupported bytecode version, compile the source again"),
  ("empty test range", b"PEK1\0\0\03\x01\x01", 3, "Invalid test range"),
  ("unknown test event", b"PEK1\0\0\04\x05", 3, "Invalid test event"),
  ("assert without its texts", b"PEK1\0\0\0Sa\05", 6, "Expected string operands"),
  ("test title of another type", b"PEK1\0\0\0T7", 4, "Expected string operand"),
  ("reject an enum nested in itself without a record", b"PEK1\x01Q\x01 \0\0", 1, "Enum nesting limit exceeded"),
  ("invalid outer loop distance", b"PEK1\0\0\0P\x02K\x01", 5, "Invalid loop distance"),
  ("unknown bytecode variant", b"PEK1\x01Q\x01\0\0\0Z \x01", 6, "Unknown enum variant"),
  ("read requires registered enum types", b"PEK1\0\0\0r", 3, "Invalid input signature"),
  ("reject truncated recovery", b"PEK1\x01q\x02\x01\0\0\0Z \x01c\0\x05", 10, "Invalid fallback length"),
  ("reject duplicate bytecode match tags", b"PEK1\x01Q\x02\0\0\0\0Z \0j\x03\x08\0\0\x01T\0\0\x01B", 16, "Invalid match variant"),
  ("reject an arm after the one of the rest", b"PEK1\x01Q\x02\0\0\0\0Z \x01j\0\x07\xff\x01\0\0\0\0\0", 10, "Unexpected match data"),
  ("reject a value in the arm of the rest", b"PEK1\x01Q\x02\0\0\0\0Z \x01j\0\x04\xff\x01\x01\0", 10, "Invalid payload binding"),
  ("reject a match with values without a last arm", b"PEK1\0\0\0T.\0\x01\x03\x01T\0", 9, "Missing match arm"),
  ("reject an arm after the last one", b"PEK1\0\0\0T.\0\x01\x04\0\0\0\0", 4, "Unexpected match data"),
  ("reject a test that is not a bool", b"PEK1\0\0\0T.\0\x01\x04\x01n\0\0", 9, "Invalid expression block value"),
  ("reject a match with values without a slot", b"PEK1\0\0\0T.\0\0\x02\0\0", 4, "Invalid match header"),
  ("reject missing field write operands", b"PEK1\0\0\0w", 3, "Missing field assignment operands"),
  ("reject mismatched field write bytecode", b"PEK1\x01R\x01\x01\0\0N\0F \0Tw\0", 12, "Invalid field assignment"),
  ("reject a literal outside its type", b"PEK1\0\0\0i\x07\x80\x04", 3, "Integer out of range"),
  ("reject an unknown number type", b"PEK1\0\0\0i\x02\0", 3, "Integer out of range"),
  ("reject a float bit operator", b"PEK1\0\0\0R\x0c\0\0\0\0\0\0\0\0R\x0c\0\0\0\0\0\0\0\0x\x0c&", 23, "Invalid float operator"),
  ("reject a decimal with a useless zero", b"PEK1\0\0\0R\x0e1.50\0", 3, "Invalid decimal value"),
  ("reject a decimal without its end", b"PEK1\0\0\0R\x0e1.5", 3, "Unterminated decimal"),
  ("reject a decimal bit operator", b"PEK1\0\0\0R\x0e1\0R\x0e1\0x\x0e&", 11, "Invalid float operator"),
  ("reject an unchecked decimal conversion", b"PEK1\0\0\0R\x0e1\0v\x0e\x01", 7, "Unsafe conversion"),
  ("reject a decimal as a text", b"PEK1\0\0\0R\x0e1\0$\x01", 7, "Expected printable value"),
  ("reject mixed number operands", b"PEK1\0\0\0i\x07\0i\x08\0x\x07+", 9, "Invalid number operands"),
  ("reject an unchecked narrowing", b"PEK1\0\0\0N\0v\x01\x07", 5, "Unsafe conversion"),
  ("reject a conversion without its error type", b"PEK1\0\0\0N\0Y\x01 ", 5, "Invalid conversion signature"),
  ("reject printing a float", b"PEK1\0\0\0R\x0c\0\0\0\0\0\0\0\0$\x01", 13, "Expected printable value"),
  ("reject an invalid char", b"PEK1\0\0\0i\x0d\x80\xe0\x06", 3, "Integer out of range"),
  ("reject an unchecked char conversion", b"PEK1\0\0\0N\0v\x01\x0d", 5, "Invalid conversion"),
  ("reject an unknown text method", b"PEK1\0\0\0Sa\0O?\x01", 6, "Unknown text method"),
  ("reject a text method without operands", b"PEK1\0\0\0O\0\x01", 3, "Stack underflow"),
  ("reject iterating a number", b"PEK1\0\0\0N\0X\x0d\0\0", 5, "Expected text operand"),
  ("reject a list type with two members", b"PEK1\x01l\x02\x01\x01\0\0", 1, "Invalid list type"),
  ("reject an empty array type", b"PEK1\x01a\x01\x01\0\0\0", 1, "Invalid array length"),
  ("reject the wrong number of array values", b"PEK1\x01a\x01\x01\x02\0\0N\0# \x01", 9, "Invalid list type"),
  ("reject a list element of another type", b"PEK1\x01l\x01\x01\0\0Sa\0# \x01", 9, "Invalid list element"),
  ("reject an unknown list method", b"PEK1\x01l\x01\x01\0\0# \0@?\x01\x01", 9, "Unknown list method"),
  ("reject changing the size of an array", b"PEK1\x01a\x01\x01\x02\0\0N\0N\0# \x02N\0@\x04\x01\x1f", 16, "Invalid list method"),
  ("reject a position in a number", b"PEK1\x01l\x01\x01\0\0N\0N\0)", 10, "Expected list and position"),
  ("reject writing another type in a list", b"PEK1\x01l\x01\x01\0\0# \0N\0Sa\0;", 14, "Invalid list element"),
  ("reject iterating without a list", b"PEK1\x01l\x01\x01\0\0N\0:\0\0", 8, "Expected list operand"),
  ("position table longer than the file", b"PEK1\0\0\0N\x02\xff\0\0\0PEKP", 0, "Invalid position table"),
  ("reject an unknown native function", b"PEK1\0\0\00\0\x0astd/math.x", 3, "Unknown native function, this file needs another version of Peak"),
  ("reject a native index out of order", b"PEK1\0\0\0R\x0c\0\0\0\0\0\0\0\00\x01\x0dstd/math.sqrt", 13, "Invalid native index"),
  ("reject a native argument of another type", b"PEK1\0\0\0N\00\0\x0dstd/math.sqrt", 5, "Invalid argument type"),
  ("reject a native call without arguments", b"PEK1\0\0\00\0\x0dstd/math.sqrt", 3, "Stack underflow"),
  ("reject arguments in a repeated position", b"PEK1\0\0\0N\0N\0d\x02\0\0", 7, "Invalid argument order"),
  ("reject an argument that does not exist", b"PEK1\0\0\0N\0N\0d\x02\0\x02", 7, "Invalid argument order"),
  ("reject the order of missing arguments", b"PEK1\0\0\0N\0d\x02\x01\0", 5, "Invalid argument order"),
  ("reject awaiting a number", b"PEK1\0\0\0N\0l", 5, "Expected a task"),
  ("reject a task in the main code", b"PEK1\0\0\0b\0", 3, "Invalid start of a task"),
  ("reject a task that starts twice", b"PEK1\x01t\x01\x01\x01\0 \x07b\0b\0N\0U\0", 10, "Invalid start of a task"),
  ("reject the error of a task that cannot fail", b"PEK1\x01t\x01\x01\x01\0 \x05b\x01N\0U\0", 8, "Invalid start of a task"),
  ("reject a task type with two results", b"PEK1\x01t\x02\x01\x01\0\0", 1, "Invalid task type"),
  ("reject a generator outside a function", b"PEK1\0\0\0,\x09", 3, "Invalid task instruction"),
  ("reject a yield in the main code", b"PEK1\0\0\0N\0,\x0b", 5, "Invalid task instruction"),
  ("reject a resume without a generator", b"PEK1\0\0\0N\0,\x0c", 5, "Invalid task instruction"),
  ("reject an advance without a generator", b"PEK1\0\0\0N\0,\x0e", 5, "Invalid task instruction"),
  ("reject an output without a generator", b"PEK1\0\0\0N\0,\x12", 5, "Invalid task instruction"),
  ("reject reading the output of a number", b"PEK1\0\0\0N\0,\x13\x01", 5, "Invalid task instruction"),
  ("reject awaiting the time", b"PEK1\0\0\0,\x19l", 5, "Expected a task"),
  ("reject an unknown task instruction", b"PEK1\0\0\0,\x06", 3, "Invalid task instruction"),
  ("reject a promise of a number", b"PEK1\0\0\0,\x04\x01", 3, "Invalid task instruction"),
  ("reject a result without a task", b"PEK1\0\0\0N\0N\0,\x05\0", 7, "Invalid task instruction"),
  ("reject an open await of a number", b"PEK1\0\0\0N\0,\x02\x01", 5, "Invalid task instruction"),
  ("reject owning a number", b"PEK1\0\0\0N\0,\0", 5, "Expected a task"),
  ("reject cancelling a number", b"PEK1\0\0\0N\0N\0'\x01", 7, "Invalid cancellation"),
  ("reject a pause without a number", b"PEK1\0\0\0TQ", 4, "Invalid pause"),
  ("reject a hash without operands", b"PEK1\0\0\0N\0q\x01", 5, "Invalid hash operands"),
  ("reject a hash of another type", b"PEK1\0\0\0N\0Tq\x01", 6, "Invalid hash operands"),
  ("reject a hash of a struct type", b"PEK1\0\0\0N\0N\0q ", 7, "Invalid hash operands"),
  ("reject a truncated native name", b"PEK1\0\0\00\0?std", 3, "Missing native function"),
  ("reject a value of an unknown function", b"PEK1\x01c\x02\x01\x01\x01\x01\x01\x01\x03L\0U\0z \x01", 14, "Invalid function value"),
  ("reject a function value of another type", b"PEK1\x01c\x02\x01\x01\x01\x01\x01\x03\x02TU\0z \0", 13, "Invalid function value"),
  ("reject a function argument of another type", b"PEK1\x01c\x02\x01\x01\x01\x01\x01\x01\x03L\0U\0z \0Tk\x01", 18, "Invalid argument type"),
  ("reject a function without its captured values", b"PEK1\x02c\x02\x01\x01R\x01\x01\x01\x02!\x01\x01\x03L\x01U\0z \0", 18, "Missing captured values"),
  ("reject an operation without its lists", b"PEK1\0\0\0,\x07", 3, "Invalid task instruction"),
  ("reject an exit status that is not a number", b"PEK1\0\0\0,\x08", 3, "Invalid task instruction"),
  ("reject other captured values", b"PEK1\x02c\x02\x01\x01R\x01\x01\x01\x02!\x01\x01\x03L\x01U\0N\0z \0", 20, "Invalid captured values"),
];

fn native(name: &str) -> Option<&'static Native> {
  static SQRT: Native = Native {
    name: "std/math.sqrt",
    parameters: &[crate::program::types::F64],
    result: crate::program::types::F64,
    call: |arguments| arguments.first().copied().unwrap_or_default(),
  };
  (name == SQRT.name).then_some(&SQRT)
}

/// The message of the first error, from loading or from verification.
fn check(bytes: &[u8]) -> Option<(usize, &'static str)> {
  match Program::load(bytes) {
    Err(message) => Some((0, message)),
    Ok(program) => verify(program, native).err().map(|error| (error.offset, error.message)),
  }
}

#[test]
fn damaged_bytecode_is_rejected() {
  for &(name, bytes, offset, message) in CASES {
    assert_eq!(check(bytes), Some((offset, message)), "{name}");
  }
}

#[test]
fn every_prefix_and_changed_byte_is_handled() {
  for &(_, bytes, ..) in CASES {
    for length in 0..bytes.len() {
      check(bytes.get(..length).unwrap_or_default());
    }
    for index in 4..bytes.len() {
      for value in 0..=255 {
        let mut damaged = bytes.to_vec();
        if let Some(byte) = damaged.get_mut(index) {
          *byte = value;
        }
        check(&damaged);
      }
    }
  }
}
