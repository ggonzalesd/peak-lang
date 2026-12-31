//! List operations and the element rules that decide which methods a list has.

use crate::program::{Type, types};

/// Methods of lists, in the order of `LIST_METHODS`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListOperation {
  Length,
  Capacity,
  IsEmpty,
  Reserve,
  Push,
  Insert,
  Extend,
  Pop,
  Remove,
  Clear,
  Contains,
  IndexOf,
  First,
  Last,
  Sort,
  Reverse,
  Clone,
  Slice,
  Set,
  Join,
}

const OPERATIONS: [ListOperation; 20] = [
  ListOperation::Length,
  ListOperation::Capacity,
  ListOperation::IsEmpty,
  ListOperation::Reserve,
  ListOperation::Push,
  ListOperation::Insert,
  ListOperation::Extend,
  ListOperation::Pop,
  ListOperation::Remove,
  ListOperation::Clear,
  ListOperation::Contains,
  ListOperation::IndexOf,
  ListOperation::First,
  ListOperation::Last,
  ListOperation::Sort,
  ListOperation::Reverse,
  ListOperation::Clone,
  ListOperation::Slice,
  ListOperation::Set,
  ListOperation::Join,
];

impl ListOperation {
  /// The operation with this index, or `None` if there is none.
  pub fn from_index(index: u32) -> Option<Self> {
    let index = usize::try_from(index).ok()?;
    OPERATIONS.get(index).copied()
  }
}

/// Which elements a method accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementRule {
  Any,
  /// Equal, for `contains`.
  Equal,
  /// Ordered, for `sort`.
  Ordered,
  /// Text or char, for `join`.
  Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListMethod {
  pub name: &'static str,
  /// Parameters: i int, e element, l list of the same element, t text.
  pub parameters: &'static str,
  /// Results: v void, i int, b bool, t text, e Option of the element, n
  /// Option of int, s same type, l Option of a list, r Result of void with
  /// IndexError.
  pub result: char,
  /// Read without parentheses.
  pub property: bool,
  /// Not available in arrays.
  pub resizes: bool,
  pub rule: ElementRule,
}

pub const LIST_METHODS: [ListMethod; 20] = [
  ListMethod {
    name: "length",
    parameters: "",
    result: 'i',
    property: true,
    resizes: false,
    rule: ElementRule::Any,
  },
  ListMethod {
    name: "capacity",
    parameters: "",
    result: 'i',
    property: true,
    resizes: true,
    rule: ElementRule::Any,
  },
  ListMethod {
    name: "is_empty",
    parameters: "",
    result: 'b',
    property: false,
    resizes: false,
    rule: ElementRule::Any,
  },
  ListMethod {
    name: "reserve",
    parameters: "i",
    result: 'v',
    property: false,
    resizes: true,
    rule: ElementRule::Any,
  },
  ListMethod {
    name: "push",
    parameters: "e",
    result: 'v',
    property: false,
    resizes: true,
    rule: ElementRule::Any,
  },
  ListMethod {
    name: "insert",
    parameters: "ie",
    result: 'v',
    property: false,
    resizes: true,
    rule: ElementRule::Any,
  },
  ListMethod {
    name: "extend",
    parameters: "l",
    result: 'v',
    property: false,
    resizes: true,
    rule: ElementRule::Any,
  },
  ListMethod {
    name: "pop",
    parameters: "",
    result: 'e',
    property: false,
    resizes: true,
    rule: ElementRule::Any,
  },
  ListMethod {
    name: "remove",
    parameters: "i",
    result: 'e',
    property: false,
    resizes: true,
    rule: ElementRule::Any,
  },
  ListMethod {
    name: "clear",
    parameters: "",
    result: 'v',
    property: false,
    resizes: true,
    rule: ElementRule::Any,
  },
  ListMethod {
    name: "contains",
    parameters: "e",
    result: 'b',
    property: false,
    resizes: false,
    rule: ElementRule::Equal,
  },
  ListMethod {
    name: "index_of",
    parameters: "e",
    result: 'n',
    property: false,
    resizes: false,
    rule: ElementRule::Equal,
  },
  ListMethod {
    name: "first",
    parameters: "",
    result: 'e',
    property: false,
    resizes: false,
    rule: ElementRule::Any,
  },
  ListMethod {
    name: "last",
    parameters: "",
    result: 'e',
    property: false,
    resizes: false,
    rule: ElementRule::Any,
  },
  ListMethod {
    name: "sort",
    parameters: "",
    result: 'v',
    property: false,
    resizes: false,
    rule: ElementRule::Ordered,
  },
  ListMethod {
    name: "reverse",
    parameters: "",
    result: 'v',
    property: false,
    resizes: false,
    rule: ElementRule::Any,
  },
  ListMethod {
    name: "clone",
    parameters: "",
    result: 's',
    property: false,
    resizes: false,
    rule: ElementRule::Any,
  },
  ListMethod {
    name: "slice",
    parameters: "ii",
    result: 'l',
    property: false,
    resizes: false,
    rule: ElementRule::Any,
  },
  ListMethod {
    name: "set",
    parameters: "ie",
    result: 'r',
    property: false,
    resizes: false,
    rule: ElementRule::Any,
  },
  ListMethod {
    name: "join",
    parameters: "t",
    result: 't',
    property: false,
    resizes: false,
    rule: ElementRule::Text,
  },
];

/// Integer, float or fixed-size number, as in `is_number` of the C.
fn is_number(element: Type) -> bool {
  matches!(element, types::INTEGER | types::F32 | types::F64) || (types::I8..=types::U64).contains(&element)
}

/// Whether a list of this element type has a method with this rule.
pub fn valid_element(rule: ElementRule, element: Type) -> bool {
  match rule {
    ElementRule::Any => true,
    ElementRule::Equal => element < types::VOID,
    ElementRule::Ordered => element == types::TEXT || element == types::CHAR || is_number(element),
    ElementRule::Text => element == types::TEXT || element == types::CHAR,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn operations_follow_the_table() {
    for (index, operation) in OPERATIONS.iter().enumerate() {
      assert_eq!(ListOperation::from_index(index as u32), Some(*operation));
    }
    assert_eq!(ListOperation::from_index(20), None);
  }

  #[test]
  fn sort_needs_ordered_elements() {
    assert!(valid_element(ElementRule::Ordered, types::INTEGER));
    assert!(valid_element(ElementRule::Ordered, types::F64));
    assert!(valid_element(ElementRule::Ordered, types::U64));
    assert!(valid_element(ElementRule::Ordered, types::TEXT));
    assert!(valid_element(ElementRule::Ordered, types::CHAR));
    assert!(!valid_element(ElementRule::Ordered, types::BOOLEAN));
    assert!(!valid_element(ElementRule::Ordered, types::EMPTY));
  }

  #[test]
  fn join_needs_text_or_char() {
    assert!(valid_element(ElementRule::Text, types::TEXT));
    assert!(valid_element(ElementRule::Text, types::CHAR));
    assert!(!valid_element(ElementRule::Text, types::INTEGER));
  }

  #[test]
  fn equal_stops_before_void() {
    assert!(valid_element(ElementRule::Equal, types::BOOLEAN));
    assert!(!valid_element(ElementRule::Equal, types::VOID));
    assert!(valid_element(ElementRule::Any, types::VOID));
  }
}
