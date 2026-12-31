//! The methods of text.

use peak_bytecode::text::{
  TEXT_METHODS, TextOperation, Wrapper, change_case, decode_character, encode_character,
};

use crate::machine::{Machine, Run, fail, internal, out_of_memory};
use crate::value::Value;

/// The position of the first `needle` in `text`, in linear time.
pub(crate) fn find(text: &[u8], needle: &[u8]) -> Option<usize> {
  let Some(&first) = needle.first() else { return Some(0) };
  if needle.len() > text.len() {
    return None;
  }
  // For each prefix of the needle, the longest border: Knuth, Morris, Pratt.
  let mut borders = vec![0; needle.len()];
  let mut length = 0;
  for index in 1..needle.len() {
    while length > 0 && needle.get(index) != needle.get(length) {
      length = borders.get(length - 1).copied().unwrap_or(0);
    }
    length += usize::from(needle.get(index) == needle.get(length));
    if let Some(border) = borders.get_mut(index) {
      *border = length;
    }
  }
  let mut matched = 0;
  let mut index = 0;
  while index < text.len() {
    if matched == 0 {
      // Skip to the next start.
      index += text.get(index..)?.iter().position(|&byte| byte == first)?;
      matched = 1;
    } else if text.get(index) == needle.get(matched) {
      matched += 1;
    } else {
      matched = borders.get(matched - 1).copied().unwrap_or(0);
      continue;
    }
    index += 1;
    if matched == needle.len() {
      return Some(index - matched);
    }
  }
  None
}

fn count_characters(mut text: &[u8]) -> usize {
  let mut count = 0;
  while !text.is_empty() {
    text = text.get(decode_character(text).1..).unwrap_or_default();
    count += 1;
  }
  count
}

/// The text from a character position, or `None` past the end.
fn find_character(mut text: &[u8], index: i64) -> Option<&[u8]> {
  let mut index = index;
  while index > 0 && !text.is_empty() {
    text = text.get(decode_character(text).1..).unwrap_or_default();
    index -= 1;
  }
  (index == 0).then_some(text)
}

fn slice(text: &[u8], start: i64, stop: i64) -> Option<&[u8]> {
  if start < 0 || stop < start {
    return None;
  }
  let first = find_character(text, start)?;
  let last = find_character(first, stop - start)?;
  first.get(..first.len() - last.len())
}

fn trim(mut text: &[u8]) -> &[u8] {
  let space = |byte: u8| byte == b' ' || (b'\t'..=b'\r').contains(&byte);
  while let [first, rest @ ..] = text
    && space(*first)
  {
    text = rest;
  }
  while let [rest @ .., last] = text
    && space(*last)
  {
    text = rest;
  }
  text
}

/// An empty result that can hold `size` bytes.
fn buffer(size: Option<usize>) -> Run<Vec<u8>> {
  let mut bytes = Vec::new();
  // The limit of the C.
  let size = size.filter(|&size| size <= usize::MAX / 4).ok_or_else(out_of_memory)?;
  bytes.try_reserve_exact(size).map_err(|_| out_of_memory())?;
  Ok(bytes)
}

fn copy(text: &[u8]) -> Run<Vec<u8>> {
  let mut bytes = buffer(Some(text.len()))?;
  bytes.extend_from_slice(text);
  Ok(bytes)
}

fn replace(mut text: &[u8], old: &[u8], new: &[u8]) -> Run<Vec<u8>> {
  if old.is_empty() {
    return copy(text);
  }
  let mut matches = Vec::new();
  let mut at = 0;
  while let Some(found) = text.get(at..).and_then(|rest| find(rest, old)) {
    matches.try_reserve(1).map_err(|_| out_of_memory())?;
    matches.push(at + found);
    at += found + old.len();
  }
  let kept = text.len() - matches.len() * old.len();
  let added = matches.len().checked_mul(new.len());
  let mut result = buffer(added.and_then(|added| added.checked_add(kept)))?;
  let mut copied = 0;
  for found in matches {
    result.extend_from_slice(text.get(..found - copied).unwrap_or_default());
    result.extend_from_slice(new);
    text = text.get(found - copied + old.len()..).unwrap_or_default();
    copied = found + old.len();
  }
  result.extend_from_slice(text);
  Ok(result)
}

fn repeat(text: &[u8], count: i64) -> Run<Vec<u8>> {
  let count = usize::try_from(count).map_err(|_| fail("Negative repeat count"))?;
  let count = if text.is_empty() { 0 } else { count };
  let mut result = buffer(text.len().checked_mul(count))?;
  for _ in 0..count {
    result.extend_from_slice(text);
  }
  Ok(result)
}

/// The size of a letter never changes with its case.
fn recase(mut text: Vec<u8>, upper: bool) -> Vec<u8> {
  let mut at = 0;
  let mut letter = Vec::new();
  while let Some(rest) = text.get(at..).filter(|rest| !rest.is_empty()) {
    let (point, size) = decode_character(rest);
    let changed = change_case(point, upper);
    if changed != point {
      letter.clear();
      encode_character(changed, &mut letter);
      if let Some(target) = text.get_mut(at..at + letter.len()) {
        target.copy_from_slice(&letter);
      }
    }
    at += size;
  }
  text
}

impl Machine<'_> {
  pub(crate) fn text_method(&mut self, method: TextOperation) -> Run {
    let shape = TEXT_METHODS.get(method as usize).ok_or_else(|| internal("unknown method"))?;
    // Operands stay on the stack because the result can trigger a collection.
    let count = shape.parameters.len() + 1;
    let from = self.top_start(count)?;
    let mut operands = [Value::default(); 3];
    for (operand, &value) in operands.iter_mut().zip(self.task.stack.iter().skip(from)) {
      *operand = value;
    }
    let result = if shape.wrapper == Wrapper::Listed {
      self.text_list(method, &operands)?
    } else {
      self.text_result(method, &operands)?
    };
    self.task.stack.truncate(from);
    self.push(result);
    Ok(())
  }

  fn text_result(&mut self, method: TextOperation, operands: &[Value; 3]) -> Run<Value> {
    use TextOperation as Method;
    let [subject, first, second] = operands;
    let text = self.text(subject)?;
    let other = || self.text(first);
    let number = |length: usize| Value::number(length as i64);
    let bytes = match method {
      Method::Length => return Ok(number(count_characters(text))),
      Method::ByteLength => return Ok(number(text.len())),
      Method::IsEmpty => return Ok(Value::boolean(text.is_empty())),
      Method::Contains => return Ok(Value::boolean(find(text, other()?).is_some())),
      Method::StartsWith => return Ok(Value::boolean(text.starts_with(other()?))),
      Method::EndsWith => return Ok(Value::boolean(text.ends_with(other()?))),
      Method::IndexOf => {
        let found = find(text, other()?).and_then(|at| text.get(..at));
        return Ok(found.map_or_else(Value::none, |before| number(count_characters(before))));
      }
      Method::Slice => match slice(text, first.bits, second.bits) {
        Some(part) => copy(part)?,
        None => return Ok(Value::none()),
      },
      Method::Trim => copy(trim(text))?,
      Method::Replace => replace(text, other()?, self.text(second)?)?,
      Method::Repeat => repeat(text, first.bits)?,
      Method::ToUpper | Method::ToLower => recase(copy(text)?, method == Method::ToUpper),
      Method::Chars | Method::Bytes | Method::Split => return Err(internal("not a list method")),
    };
    self.new_text(bytes)
  }

  /// The methods that return a list.
  fn text_list(&mut self, method: TextOperation, operands: &[Value; 3]) -> Run<Value> {
    let [subject, separator, _] = operands;
    let text = self.text(subject)?;
    let capacity = match method {
      TextOperation::Bytes => text.len(),
      TextOperation::Chars => count_characters(text),
      _ => 1,
    };
    let result = self.new_list(capacity)?;
    // Keep it alive while its elements are created.
    self.push(result);
    if method == TextOperation::Split {
      self.split(result.object, subject, separator)?;
    } else {
      self.characters(result.object, subject, method == TextOperation::Bytes)?;
    }
    self.pop()
  }

  fn characters(&mut self, list: u32, subject: &Value, bytes: bool) -> Run {
    // The text moves out so that the list can change.
    let text = copy(self.text(subject)?)?;
    let list = self.heap.list_mut(list).ok_or_else(|| internal("not a list"))?;
    let mut rest = &text[..];
    while let Some(&first) = rest.first() {
      let (point, size) = if bytes { (u32::from(first), 1) } else { decode_character(rest) };
      rest = rest.get(size..).unwrap_or_default();
      list.items.push(Value::number(point.into()));
    }
    Ok(())
  }

  /// Splitting by an empty text returns the whole text.
  fn split(&mut self, list: u32, subject: &Value, separator: &Value) -> Run {
    let mut start = Some(0);
    while let Some(at) = start {
      let size = self.text(separator)?.len();
      let rest = self.text(subject)?.get(at..).unwrap_or_default();
      let end = if size == 0 { None } else { find(rest, self.text(separator)?) };
      let part = copy(rest.get(..end.unwrap_or(rest.len())).unwrap_or_default())?;
      start = end.map(|end| at + end + size);
      let part = self.new_text(part)?;
      self.push(part);
      self.reserve_items(list, 1)?;
      let part = self.pop()?;
      self.heap.list_mut(list).ok_or_else(|| internal("not a list"))?.items.push(part);
    }
    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn finds_like_a_search_of_every_position() {
    let words = |length: u32| {
      (0..1u32 << length).map(move |bits| {
        (0..length).map(|at| if bits >> at & 1 == 0 { b'a' } else { b'b' }).collect::<Vec<u8>>()
      })
    };
    for text in (0..8).flat_map(words) {
      for needle in (0..5).flat_map(words) {
        let slow = (0..=text.len()).find(|&at| text[at..].starts_with(&needle));
        assert_eq!(find(&text, &needle), slow, "{text:?} {needle:?}");
      }
    }
  }
}
