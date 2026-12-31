//! The parts of the protocol that the server uses.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A request, a notification without `id`, or an answer without `method`.
#[derive(Deserialize)]
pub(crate) struct Message {
  pub id: Option<Value>,
  pub method: Option<String>,
  #[serde(default)]
  pub params: Value,
}

/// Both start at zero. The unit of the character is agreed at the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Position {
  pub line: u32,
  pub character: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(crate) struct Range {
  pub start: Position,
  pub end: Position,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(crate) struct Problem {
  pub range: Range,
  pub severity: u8,
  pub code: &'static str,
  pub source: &'static str,
  pub message: String,
  #[serde(skip_serializing_if = "<[u8]>::is_empty")]
  pub tags: &'static [u8],
}

#[derive(Serialize)]
pub(crate) struct Problems<'a> {
  pub uri: &'a str,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub version: Option<i64>,
  pub diagnostics: &'a [Problem],
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TextEdit {
  pub range: Range,
  pub new_text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Opened {
  pub text_document: OpenedDocument,
}

#[derive(Deserialize)]
pub(crate) struct OpenedDocument {
  pub uri: String,
  pub version: i64,
  pub text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Changed {
  pub text_document: ChangedDocument,
  pub content_changes: Vec<Change>,
}

#[derive(Deserialize)]
pub(crate) struct ChangedDocument {
  pub uri: String,
  pub version: i64,
}

/// The server asks for the whole text in each change.
#[derive(Deserialize)]
pub(crate) struct Change {
  pub text: String,
}

/// The parameters of what the user asks about a name.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AtPosition {
  pub text_document: DocumentName,
  pub position: Position,
  /// Only in `rename`.
  pub new_name: Option<String>,
  /// Each request has other things here.
  pub context: Option<ReferenceContext>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReferenceContext {
  /// Only in `references`.
  pub include_declaration: Option<bool>,
}

/// The parameters of what only names a document.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InDocument {
  pub text_document: DocumentName,
}

#[derive(Deserialize)]
pub(crate) struct DocumentName {
  pub uri: String,
}
