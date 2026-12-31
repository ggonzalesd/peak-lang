//! Text operations and UTF-8 characters. Positions count characters, not bytes.

use crate::program::{Type, types};

/// Methods of text, in the order of `TEXT_METHODS`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextOperation {
  Length,
  ByteLength,
  IsEmpty,
  Contains,
  StartsWith,
  EndsWith,
  IndexOf,
  Slice,
  Trim,
  ToUpper,
  ToLower,
  Replace,
  Repeat,
  Chars,
  Bytes,
  Split,
}

const OPERATIONS: [TextOperation; 16] = [
  TextOperation::Length,
  TextOperation::ByteLength,
  TextOperation::IsEmpty,
  TextOperation::Contains,
  TextOperation::StartsWith,
  TextOperation::EndsWith,
  TextOperation::IndexOf,
  TextOperation::Slice,
  TextOperation::Trim,
  TextOperation::ToUpper,
  TextOperation::ToLower,
  TextOperation::Replace,
  TextOperation::Repeat,
  TextOperation::Chars,
  TextOperation::Bytes,
  TextOperation::Split,
];

impl TextOperation {
  /// The operation with this index, or `None` if there is none.
  pub fn from_index(index: u32) -> Option<Self> {
    let index = usize::try_from(index).ok()?;
    OPERATIONS.get(index).copied()
  }
}

/// How the result of a method is wrapped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrapper {
  Plain,
  /// In an Option.
  Optional,
  /// In a list.
  Listed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextMethod {
  pub name: &'static str,
  /// Read without parentheses.
  pub property: bool,
  pub parameters: &'static [Type],
  pub result: Type,
  pub wrapper: Wrapper,
}

pub const TEXT_METHODS: [TextMethod; 16] = [
  TextMethod {
    name: "length",
    property: true,
    parameters: &[],
    result: types::INTEGER,
    wrapper: Wrapper::Plain,
  },
  TextMethod {
    name: "byte_length",
    property: true,
    parameters: &[],
    result: types::INTEGER,
    wrapper: Wrapper::Plain,
  },
  TextMethod {
    name: "is_empty",
    property: false,
    parameters: &[],
    result: types::BOOLEAN,
    wrapper: Wrapper::Plain,
  },
  TextMethod {
    name: "contains",
    property: false,
    parameters: &[types::TEXT],
    result: types::BOOLEAN,
    wrapper: Wrapper::Plain,
  },
  TextMethod {
    name: "starts_with",
    property: false,
    parameters: &[types::TEXT],
    result: types::BOOLEAN,
    wrapper: Wrapper::Plain,
  },
  TextMethod {
    name: "ends_with",
    property: false,
    parameters: &[types::TEXT],
    result: types::BOOLEAN,
    wrapper: Wrapper::Plain,
  },
  TextMethod {
    name: "index_of",
    property: false,
    parameters: &[types::TEXT],
    result: types::INTEGER,
    wrapper: Wrapper::Optional,
  },
  TextMethod {
    name: "slice",
    property: false,
    parameters: &[types::INTEGER, types::INTEGER],
    result: types::TEXT,
    wrapper: Wrapper::Optional,
  },
  TextMethod { name: "trim", property: false, parameters: &[], result: types::TEXT, wrapper: Wrapper::Plain },
  TextMethod {
    name: "to_upper",
    property: false,
    parameters: &[],
    result: types::TEXT,
    wrapper: Wrapper::Plain,
  },
  TextMethod {
    name: "to_lower",
    property: false,
    parameters: &[],
    result: types::TEXT,
    wrapper: Wrapper::Plain,
  },
  TextMethod {
    name: "replace",
    property: false,
    parameters: &[types::TEXT, types::TEXT],
    result: types::TEXT,
    wrapper: Wrapper::Plain,
  },
  TextMethod {
    name: "repeat",
    property: false,
    parameters: &[types::INTEGER],
    result: types::TEXT,
    wrapper: Wrapper::Plain,
  },
  TextMethod {
    name: "chars",
    property: false,
    parameters: &[],
    result: types::CHAR,
    wrapper: Wrapper::Listed,
  },
  TextMethod { name: "bytes", property: false, parameters: &[], result: types::U8, wrapper: Wrapper::Listed },
  TextMethod {
    name: "split",
    property: false,
    parameters: &[types::TEXT],
    result: types::TEXT,
    wrapper: Wrapper::Listed,
  },
];

/// Any code point except zero and the surrogates.
pub fn valid_character(point: i64) -> bool {
  (1..=0x10FFFF).contains(&point) && !(0xD800..=0xDFFF).contains(&point)
}

/// Reads one character from the start of `bytes`. Returns the code point and
/// the number of bytes read. An invalid byte reads as U+FFFD and one byte. An
/// empty slice reads nothing.
pub fn decode_character(bytes: &[u8]) -> (u32, usize) {
  let Some(&first) = bytes.first() else {
    return (0, 0);
  };
  let first = u32::from(first);
  let (mut size, smallest) = match first {
    0..0x80 => (1, 0),
    0xC0..0xE0 => (2, 0x80),
    0xE0..0xF0 => (3, 0x800),
    0xF0..0xF8 => (4, 0x10000),
    _ => (0, 0),
  };
  let mut value = if size == 1 { first } else { first & (0x7F >> size) };
  for index in 1..size {
    match bytes.get(index) {
      // The end of the slice is not a continuation byte.
      Some(&byte) if byte >> 6 == 2 => value = value << 6 | u32::from(byte & 63),
      _ => {
        size = 0;
        break;
      }
    }
  }
  if size == 0 || value < smallest || !valid_character(i64::from(value)) {
    return (0xFFFD, 1);
  }
  (value, size)
}

/// Appends the UTF-8 bytes of a code point. A value above U+10FFFF takes four
/// bytes too, and its lead byte keeps the low eight bits, as in the C.
pub fn encode_character(point: u32, out: &mut Vec<u8>) {
  let size = match point {
    0..0x80 => 1,
    0x80..0x800 => 2,
    0x800..0x10000 => 3,
    _ => 4,
  };
  let lead: u32 = match size {
    1 => 0,
    2 => 0xC0,
    3 => 0xE0,
    _ => 0xF0,
  };
  let mut rest = point;
  let mut tail = Vec::with_capacity(size - 1);
  for _ in 1..size {
    tail.push(0x80 | (rest & 63) as u8);
    rest >>= 6;
  }
  out.push((lead | rest) as u8);
  out.extend(tail.iter().rev());
}

/// A range of letters where the uppercase one is `first` to `last`.
struct CaseRange {
  first: u32,
  last: u32,
  /// One means that both cases alternate.
  distance: u32,
}

const CASE_RANGES: &[CaseRange] = &[
  CaseRange { first: 0x41, last: 0x5A, distance: 32 },
  CaseRange { first: 0xC0, last: 0xD6, distance: 32 },
  CaseRange { first: 0xD8, last: 0xDE, distance: 32 },
  CaseRange { first: 0x100, last: 0x12E, distance: 1 },
  CaseRange { first: 0x132, last: 0x136, distance: 1 },
  CaseRange { first: 0x139, last: 0x147, distance: 1 },
  CaseRange { first: 0x14A, last: 0x176, distance: 1 },
  CaseRange { first: 0x179, last: 0x17D, distance: 1 },
  CaseRange { first: 0x386, last: 0x386, distance: 38 },
  CaseRange { first: 0x388, last: 0x38A, distance: 37 },
  CaseRange { first: 0x38C, last: 0x38C, distance: 64 },
  CaseRange { first: 0x38E, last: 0x38F, distance: 63 },
  CaseRange { first: 0x391, last: 0x3A1, distance: 32 },
  CaseRange { first: 0x3A3, last: 0x3AB, distance: 32 },
  CaseRange { first: 0x400, last: 0x40F, distance: 80 },
  CaseRange { first: 0x410, last: 0x42F, distance: 32 },
  CaseRange { first: 0x460, last: 0x480, distance: 1 },
  CaseRange { first: 0x48A, last: 0x4BE, distance: 1 },
  CaseRange { first: 0x4C0, last: 0x4C0, distance: 15 },
  CaseRange { first: 0x4C1, last: 0x4CD, distance: 1 },
  CaseRange { first: 0x4D0, last: 0x52E, distance: 1 },
];

/// Changes the case of a letter in Latin, Greek and Cyrillic. Other code
/// points stay the same. The size of a code point never changes.
pub fn change_case(point: u32, upper: bool) -> u32 {
  if point == 0x178 && !upper {
    return 0xFF;
  }
  if point == 0xFF && upper {
    return 0x178;
  }
  if point == 0x3C2 && upper {
    return 0x3A3;
  }
  for range in CASE_RANGES {
    // Wrapping, as in the C, so a small point gives a large capital.
    let capital = if upper { point.wrapping_sub(range.distance) } else { point };
    if capital < range.first || capital > range.last {
      continue;
    }
    if range.distance == 1 && (capital - range.first) % 2 != 0 {
      continue;
    }
    return if upper { capital } else { point.wrapping_add(range.distance) };
  }
  point
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn operations_follow_the_table() {
    for (index, operation) in OPERATIONS.iter().enumerate() {
      assert_eq!(TextOperation::from_index(index as u32), Some(*operation));
    }
    assert_eq!(TextOperation::from_index(16), None);
    assert_eq!(TextOperation::from_index(u32::MAX), None);
  }

  #[test]
  fn methods_have_the_right_shape() {
    let slice = TEXT_METHODS[TextOperation::Slice as usize];
    assert_eq!(slice.name, "slice");
    assert_eq!(slice.parameters, &[types::INTEGER, types::INTEGER]);
    assert_eq!(slice.wrapper, Wrapper::Optional);
    assert!(TEXT_METHODS[TextOperation::Length as usize].property);
    assert!(!TEXT_METHODS[TextOperation::Trim as usize].property);
  }

  #[test]
  fn characters_are_valid_outside_surrogates() {
    assert!(!valid_character(0));
    assert!(valid_character(0x41));
    assert!(!valid_character(0xD800));
    assert!(!valid_character(0xDFFF));
    assert!(valid_character(0x10FFFF));
    assert!(!valid_character(0x110000));
    assert!(!valid_character(-1));
  }

  #[test]
  fn decoding_reads_each_size() {
    assert_eq!(decode_character(b"A"), (0x41, 1));
    assert_eq!(decode_character("é".as_bytes()), (0xE9, 2));
    assert_eq!(decode_character("€".as_bytes()), (0x20AC, 3));
    assert_eq!(decode_character("😀".as_bytes()), (0x1F600, 4));
    assert_eq!(decode_character(&[]), (0, 0));
  }

  #[test]
  fn decoding_marks_invalid_bytes() {
    assert_eq!(decode_character(&[0x80]), (0xFFFD, 1));
    assert_eq!(decode_character(&[0xF8]), (0xFFFD, 1));
    // Truncated: the slice ends in the middle of a character.
    assert_eq!(decode_character(&[0xE2, 0x82]), (0xFFFD, 1));
    // Overlong encoding of a slash.
    assert_eq!(decode_character(&[0xC0, 0xAF]), (0xFFFD, 1));
    // Surrogate.
    assert_eq!(decode_character(&[0xED, 0xA0, 0x80]), (0xFFFD, 1));
    // Zero is not a character.
    assert_eq!(decode_character(&[0]), (0xFFFD, 1));
  }

  #[test]
  fn encoding_round_trips() {
    for point in [0x41, 0xE9, 0x20AC, 0x1F600, 0x10FFFF] {
      let mut bytes = Vec::new();
      encode_character(point, &mut bytes);
      assert_eq!(decode_character(&bytes), (point, bytes.len()));
    }
  }

  #[test]
  fn cases_change() {
    assert_eq!(change_case(0x61, true), 0x41);
    assert_eq!(change_case(0x41, false), 0x61);
    assert_eq!(change_case(0xFF, true), 0x178);
    assert_eq!(change_case(0x178, false), 0xFF);
    assert_eq!(change_case(0x3C2, true), 0x3A3);
    assert_eq!(change_case(0x3A3, false), 0x3C3);
    assert_eq!(change_case(0x101, true), 0x100);
    assert_eq!(change_case(0x100, true), 0x100);
    assert_eq!(change_case(0x30, true), 0x30);
  }
}
