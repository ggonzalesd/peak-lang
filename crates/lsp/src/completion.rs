//! The names that the editor offers while the user writes.

use peak_check::{Meaning, Note, Place};
use peak_syntax::lexer::TokenKind;
use serde_json::{Value, json};

use crate::cursor::{Cursor, has_offers};
use crate::hover::describe;
use crate::index::Index;
use crate::paths::{paths, written_path};
use crate::position::Lines;
use crate::protocol::AtPosition;
use crate::server::{Refusal, Server, parameters};
use crate::signature::Signature;

/// The kinds of the protocol.
const KEYWORD: u8 = 14;
/// The protocol has no kind for a macro, so it is the one of a function.
const MACRO: u8 = 3;
const BASIC_TYPE: u8 = 7;
const PROPERTY: u8 = 10;
const FILE: u8 = 17;
const FOLDER: u8 = 19;
/// The only tag of the protocol.
const DEPRECATED: u8 = 1;

const STATEMENTS: [&str; 33] = [
  "assert",
  "async",
  "break",
  "const",
  "continue",
  "describe",
  "enum",
  "export",
  "extern",
  "fail",
  "fn",
  "gen",
  "for",
  "from",
  "if",
  "impl",
  "interface",
  "let",
  "loop",
  "macro",
  "match",
  "mock",
  "native",
  "parallel",
  "private",
  "record",
  "return",
  "yield",
  "static",
  "struct",
  "test",
  "type",
  "using",
];
const VALUES: [&str; 11] =
  ["using", "async", "true", "false", "match", "mock", "move", "Some", "None", "Ok", "Err"];
const TYPES: [&str; 29] = [
  "readonly",
  "int",
  "float",
  "decimal",
  "string",
  "bool",
  "char",
  "i8",
  "i16",
  "i32",
  "i64",
  "u8",
  "u16",
  "u32",
  "u64",
  "f32",
  "f64",
  "void",
  "Option",
  "Result",
  "Task",
  "Self",
  "CastError",
  "Exit",
  "IndexError",
  "IoError",
  "ParseError",
  "TaskCancelled",
  "TaskError",
];

fn kind(meaning: Meaning) -> u8 {
  match meaning {
    Meaning::Method => 2,
    Meaning::Function | Meaning::Macro | Meaning::Decorator => 3,
    Meaning::Field => 5,
    Meaning::Variable | Meaning::Parameter => 6,
    Meaning::Alias => 7,
    Meaning::Interface => 8,
    Meaning::Module => 9,
    Meaning::Enum => 13,
    Meaning::Variant => 20,
    Meaning::Constant => 21,
    Meaning::Struct => 22,
    Meaning::TypeParameter => 25,
  }
}

/// What is closer to the code goes first.
fn rank(meaning: Meaning) -> &'static str {
  match meaning {
    Meaning::Variable | Meaning::Parameter | Meaning::Field | Meaning::Variant => "1",
    Meaning::Constant | Meaning::Function | Meaning::Method => "2",
    _ => "3",
  }
}

fn word(name: &str, kind: u8) -> Value {
  json!({ "label": name, "kind": kind, "sortText": format!("4{name}") })
}

impl Server {
  /// The names that are valid at a position. Null if nobody knows.
  pub(crate) fn completion(&mut self, params: Value) -> Result<Value, Refusal> {
    let request: AtPosition = parameters(params)?;
    let document = self.document(&request.text_document.uri)?;
    let lines = Lines::new(&document.text, self.encoding);
    let offset = lines.offset(request.position);
    if let Some((start, written)) = written_path(&document.text, offset) {
      let range = json!({ "start": lines.position(start), "end": request.position });
      let found = paths(document, written).into_iter().map(|(path, is_folder)| {
        let kind = if is_folder { FOLDER } else { FILE };
        json!({ "label": path, "kind": kind, "textEdit": { "range": range, "newText": path } })
      });
      return Ok(json!(found.collect::<Vec<_>>()));
    }
    let Some(cursor) = Cursor::new(&document.text, offset).filter(|cursor| !cursor.declares()) else {
      return Ok(Value::Null);
    };
    if let Some(given) = given(&cursor) {
      return Ok(json!(given.iter().map(|name| word(name, KEYWORD)).collect::<Vec<_>>()));
    }
    if matches!(cursor.previous, Some((TokenKind::Hash, _))) {
      let index = self.index(&request.text_document.uri)?;
      let macros = index.as_deref().map(Index::macros).unwrap_or_default();
      let found = macros.into_iter();
      let found = found.map(|name| json!({ "label": name, "kind": MACRO, "sortText": format!("2{name}") }));
      return Ok(json!(found.collect::<Vec<_>>()));
    }
    let Some(index) = cursor.complete(document, &self.documents, has_offers) else { return Ok(Value::Null) };
    let offers = index.offers();
    let mut items: Vec<_> = offers.notes.iter().map(|note| Self::item(&index, note)).collect();
    if offers.place == Place::Value {
      items.extend(Self::arguments(&cursor, &index));
    }
    if cursor.quote.is_none() {
      items.extend(words(&cursor, offers.place));
    }
    Ok(if items.is_empty() { Value::Null } else { json!(items) })
  }

  fn item(index: &Index, note: &Note) -> Value {
    let name = &*note.name;
    let sort = format!("{}{name}", rank(note.meaning));
    let mut item = json!({ "label": name, "kind": kind(note.meaning), "sortText": sort });
    if let Some(code) = describe(index, note) {
      item["detail"] = code.into();
    }
    let comment = index.explain(note);
    if !comment.is_empty() {
      item["documentation"] = json!({ "kind": "markdown", "value": comment });
    }
    if index.is_deprecated(note) {
      item["tags"] = json!([DEPRECATED]);
    }
    item
  }

  /// The names of the parameters, at the start of an argument.
  fn arguments(cursor: &Cursor<'_>, index: &Index) -> Vec<Value> {
    if !matches!(cursor.previous, Some((TokenKind::OpenParen | TokenKind::Comma, _))) {
      return Vec::new();
    }
    let Some(signature) = Signature::new(cursor, index).filter(|found| found.is_declared) else {
      return Vec::new();
    };
    let parameters = signature.parameters.iter().skip(signature.active_position);
    let named = parameters.filter_map(|range| {
      let code = signature.label.get(range.clone())?;
      let (name, _) = code.split_once(':')?;
      let comment = signature.doc.as_ref().and_then(|doc| doc.parameter(name)).unwrap_or_default();
      Some(json!({
        "documentation": { "kind": "markdown", "value": comment },
        "label": format!("{name}:"),
        "kind": PROPERTY,
        "detail": code,
        "insertText": format!("{name}: "),
        "sortText": format!("5{name}"),
      }))
    });
    named.collect()
  }
}

/// The names that only mean something to the parser.
fn given(cursor: &Cursor<'_>) -> Option<&'static [&'static str]> {
  let derives = cursor.open.last().and_then(|open| cursor.text.get(..open.name?));
  match cursor.owner() {
    _ if cursor.quote.is_some() => None,
    _ if derives.is_some_and(|before| before.ends_with("@derive")) => {
      Some(&["Encode", "Decode", "ToResponse"])
    }
    _ if matches!(cursor.previous, Some((TokenKind::At, _))) => Some(&["derive"]),
    "assert" => Some(&["close", "fails", "prints", "stops"]),
    "test" => Some(&["failing", "only", "skip", "skip_if", "timeout", "todo"]),
    _ => None,
  }
}

fn words(cursor: &Cursor<'_>, place: Place) -> Vec<Value> {
  let after_else = matches!(cursor.previous, Some((TokenKind::Identifier, "else")));
  let keywords = |words: &[&str]| words.iter().map(|name| word(name, KEYWORD)).collect::<Vec<_>>();
  let types = || TYPES.iter().map(|name| word(name, BASIC_TYPE));
  match place {
    Place::Unknown | Place::Value if cursor.starts_statement() => {
      let mut found = keywords(&STATEMENTS);
      if place == Place::Value {
        found.extend(types());
      }
      found
    }
    Place::Unknown if after_else => keywords(&["if"]),
    Place::Value => {
      let mut found = keywords(&VALUES);
      found.extend(types());
      found
    }
    Place::Type => types().collect(),
    _ => Vec::new(),
  }
}
