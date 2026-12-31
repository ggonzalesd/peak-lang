//! The parameters of the call that the user is writing.

use std::ops::Range;

use peak_check::Meaning;
use peak_syntax::docs::Doc;
use peak_syntax::lexer::{Lexer, TokenKind};
use serde_json::{Value, json};

use crate::cursor::{Cursor, Open};
use crate::docs::markdown;
use crate::hover::describe;
use crate::index::Index;
use crate::position::{Encoding, Lines};
use crate::protocol::AtPosition;
use crate::server::{Refusal, Server, parameters};

pub(crate) struct Signature {
  pub label: String,
  pub doc: Option<Doc>,
  /// In bytes of the label, without the receiver.
  pub parameters: Vec<Range<usize>>,
  /// The position of the argument at the cursor.
  pub active_position: usize,
  /// The parameters have names that a call can use.
  pub is_declared: bool,
}

/// The call around the cursor. A list can be between them, but not a block.
fn call<'c>(cursor: &'c Cursor<'_>) -> Option<&'c Open> {
  let mut inner = cursor.open.iter().rev().skip_while(|open| open.kind == TokenKind::OpenBracket);
  inner.next().filter(|open| open.kind == TokenKind::OpenParen && open.name.is_some())
}

/// The parts between the first parentheses of a declaration.
fn split(label: &str) -> Vec<Range<usize>> {
  let mut lexer = Lexer::new(label, 0);
  let (mut found, mut depth, mut angles) = (Vec::new(), 0usize, 0usize);
  let mut part: Option<Range<usize>> = None;
  loop {
    let token = lexer.next_or_skip();
    let start = token.span.offset as usize;
    let end = start + token.span.length as usize;
    match token.kind {
      TokenKind::Eof => break,
      TokenKind::CloseParen if depth == 1 => break,
      TokenKind::Comma if depth == 1 && angles == 0 => {
        found.extend(part.take());
        continue;
      }
      TokenKind::OpenParen | TokenKind::OpenBracket | TokenKind::OpenBrace => {
        depth += 1;
        if depth == 1 {
          continue;
        }
      }
      TokenKind::CloseParen | TokenKind::CloseBracket | TokenKind::CloseBrace => {
        depth = depth.saturating_sub(1)
      }
      TokenKind::Less if depth > 0 => angles += 1,
      TokenKind::Greater if depth > 0 => angles = angles.saturating_sub(1),
      TokenKind::ShiftRight if depth > 0 => angles = angles.saturating_sub(2),
      _ => {}
    }
    if depth > 0 {
      part = Some(part.map_or(start, |part| part.start)..end);
    }
  }
  found.extend(part);
  found
}

impl Signature {
  /// None if the program does not say what the name before the call is.
  pub(crate) fn new(cursor: &Cursor<'_>, index: &Index) -> Option<Self> {
    let open = call(cursor)?;
    let note = index.note_at(open.name?)?;
    let declared = matches!(note.meaning, Meaning::Function | Meaning::Method);
    let value =
      matches!(note.meaning, Meaning::Variable | Meaning::Constant | Meaning::Parameter | Meaning::Field);
    if !declared && note.meaning != Meaning::Variant && !(value && note.detail.starts_with("fn(")) {
      return None;
    }
    let label = describe(index, note)?;
    let mut parameters = split(&label);
    let text = |range: &Range<usize>| label.get(range.clone()).unwrap_or_default();
    // The functions of the prelude for lists take the list as any other value.
    let receiver = parameters.first().is_some_and(|first| {
      text(first) == "this" || open.is_member && note.meaning == Meaning::Function && text(first) == "list: L"
    });
    if receiver {
      parameters.remove(0);
    }
    let is_declared = declared && note.target.is_some();
    Some(Self { label, doc: index.doc(note).cloned(), parameters, active_position: open.commas, is_declared })
  }

  /// The parameter that the argument at the cursor gives.
  fn active(&self, cursor: &Cursor<'_>) -> usize {
    let argument = call(cursor).and_then(|open| open.argument);
    let name = argument.and_then(|(start, end)| cursor.text.get(start..end));
    let named = name.and_then(|name| {
      self.parameters.iter().position(|range| {
        let code = self.label.get(range.clone()).unwrap_or_default();
        code.split_once(':').is_some_and(|(found, _)| found == name)
      })
    });
    named.unwrap_or(self.active_position)
  }
}

impl Server {
  /// Null outside a call.
  pub(crate) fn signature(&mut self, params: Value) -> Result<Value, Refusal> {
    let request: AtPosition = parameters(params)?;
    let uri = &request.text_document.uri;
    let known = self.index(uri)?;
    let document = self.document(uri)?;
    let offset = Lines::new(&document.text, self.encoding).offset(request.position);
    let Some(cursor) = Cursor::new(&document.text, offset).filter(|cursor| call(cursor).is_some()) else {
      return Ok(Value::Null);
    };
    let find = |index: &Index| Signature::new(&cursor, index);
    // Most of the times the program is already good enough.
    let found = known.and_then(|index| find(&index)).or_else(|| {
      let index = cursor.complete(document, &self.documents, |index| find(index).is_some())?;
      find(&index)
    });
    let Some(signature) = found else { return Ok(Value::Null) };
    // These offsets are always in UTF-16.
    let place = |at: usize| Encoding::Utf16.length(signature.label.get(..at).unwrap_or_default());
    let parameters = signature.parameters.iter();
    let parameters = parameters.map(|range| {
      let mut shown = json!({ "label": [place(range.start), place(range.end)] });
      let name = signature.label.get(range.clone()).and_then(|code| code.split(':').next());
      if let Some(comment) = signature.doc.as_ref().zip(name).and_then(|(doc, name)| doc.parameter(name)) {
        shown["documentation"] = json!({ "kind": "markdown", "value": comment });
      }
      shown
    });
    let parameters: Vec<_> = parameters.collect();
    let mut shown = json!({ "label": signature.label, "parameters": parameters });
    let comment = signature.doc.as_ref().map(|doc| markdown(doc, false)).unwrap_or_default();
    if !comment.is_empty() {
      shown["documentation"] = json!({ "kind": "markdown", "value": comment });
    }
    Ok(json!({ "signatures": [shown], "activeSignature": 0, "activeParameter": signature.active(&cursor) }))
  }
}

#[cfg(test)]
mod tests {
  use super::split;

  #[test]
  fn parameters() {
    let parts = |label: &'static str| split(label).into_iter().map(|part| &label[part]).collect::<Vec<_>>();
    let code = "fn f<T>(this, a: Map<string, int[]>, b: fn(T, T) -> int = add, c: (int, int)) -> (T, T)";
    assert_eq!(parts(code), ["this", "a: Map<string, int[]>", "b: fn(T, T) -> int = add", "c: (int, int)"]);
    assert_eq!(parts("max() -> int"), Vec::<&str>::new());
    assert_eq!(parts("Pair(int, int)"), ["int", "int"]);
  }
}
