//! Instructions on lists and arrays.

use super::TypeKind;
use super::region::{Check, Region, Verifier};
use crate::list::{LIST_METHODS, valid_element};
use crate::program::{Type, types};

impl Verifier<'_> {
  /// The type of the elements of a list or an array.
  pub(super) fn element_type(&self, kind: Type) -> Option<Type> {
    let info = self.info(kind)?;
    if info.kind.is_list() { info.members.first().copied() } else { None }
  }

  pub(super) fn new_list(&mut self, region: &mut Region, op: u8) -> Check {
    let id = self.operand(region, "Missing list type")?;
    if op == b'"' {
      let element = self.element_type(id).ok_or("Invalid list type")?;
      let message = "Invalid list element";
      if self.last(region, 2, message)? != [element, types::INTEGER] {
        return Err(message);
      }
      self.truncate(2);
    } else {
      let count = self.operand(region, "Missing list length")?;
      let element = self.element_type(id).ok_or("Invalid list type")?;
      if matches!(self.kind(id), Some(TypeKind::Array { length }) if length != count) {
        return Err("Invalid list type");
      }
      if self.depth(region) < count as usize {
        return Err("Stack underflow");
      }
      for _ in 0..count {
        self.expect(region, element, "Invalid list element")?;
      }
    }
    self.push(id);
    Ok(())
  }

  pub(super) fn element(&mut self, region: &mut Region, op: u8) -> Check {
    let mut value = types::EMPTY;
    if op == b';' {
      value = self.pop(region, "Stack underflow")?;
    }
    let message = "Expected list and position";
    let &[list, position] = self.last(region, 2, message)? else { return Err(message) };
    let element = self.element_type(list).filter(|_| position == types::INTEGER).ok_or(message)?;
    if op == b'\\' {
      self.push(element);
      return Ok(());
    }
    self.truncate(2);
    if op == b';' && value != element {
      return Err("Invalid list element");
    }
    if op == b')' {
      self.push(element);
    }
    if op != b'(' {
      return Ok(());
    }
    let result = self.operand(region, "Missing option type")?;
    if self.kind(result) != Some(TypeKind::Option) || self.member(result, 0) != Some(element) {
      return Err("Invalid option type");
    }
    self.push(result);
    Ok(())
  }

  pub(super) fn list_method(&mut self, region: &mut Region) -> Check {
    let missing = "Missing list method";
    let id = self.operand(region, missing)?;
    let element = self.operand(region, missing)?;
    let result = self.operand(region, missing)?;
    let method = LIST_METHODS.get(id as usize).ok_or("Unknown list method")?;
    let count = method.parameters.len();
    let operands = self.last(region, count + 1, "Stack underflow")?;
    let Some((&owner, arguments)) = operands.split_first() else { return Err("Stack underflow") };
    if self.element_type(owner) != Some(element) {
      return Err("Expected list operand");
    }
    let array = matches!(self.kind(owner), Some(TypeKind::Array { .. }));
    if (method.resizes && array) || !valid_element(method.rule, element) {
      return Err("Invalid list method");
    }
    let valid = method.parameters.chars().zip(arguments).all(|(kind, &actual)| match kind {
      'i' => actual == types::INTEGER,
      't' => actual == types::TEXT,
      'e' => actual == element,
      _ => self.element_type(actual) == Some(element),
    });
    if !valid {
      return Err("Invalid argument type");
    }
    if !self.valid_result(method.result, result, owner, element) {
      return Err("Invalid list method signature");
    }
    self.truncate(count + 1);
    self.push(result);
    Ok(())
  }

  fn valid_result(&self, kind: char, result: Type, owner: Type, element: Type) -> bool {
    let optional =
      |member| self.kind(result) == Some(TypeKind::Option) && self.member(result, 0) == Some(member);
    match kind {
      'v' => result == types::VOID,
      'i' => result == types::INTEGER,
      'b' => result == types::BOOLEAN,
      't' => result == types::TEXT,
      's' => result == owner,
      'e' => optional(element),
      'n' => optional(types::INTEGER),
      'l' => {
        let inner = self.member(result, 0);
        let list = match self.kind(result) {
          Some(TypeKind::Option) => inner,
          _ => Some(result),
        };
        // A list in an Option, never the list alone.
        list.is_some_and(|list| {
          list != result && self.kind(list) == Some(TypeKind::List) && self.member(list, 0) == Some(element)
        })
      }
      _ => {
        self.kind(result) == Some(TypeKind::Result)
          && self.member(result, 0) == Some(types::VOID)
          && self.member(result, 1) == Some(types::INDEX_ERROR)
          && self.text_enum(types::INDEX_ERROR, 1)
      }
    }
  }
}
