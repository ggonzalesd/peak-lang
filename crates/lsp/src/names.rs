//! The answers about a name of an open file.

use std::rc::Rc;

use peak_check::{Meaning, Note};
use serde_json::{Map, Value, json};

use crate::documents::Document;
use crate::hover;
use crate::index::{Index, text_of};
use crate::position::Lines;
use crate::protocol::AtPosition;
use crate::server::{INVALID_PARAMS, REQUEST_FAILED, Refusal, Server, parameters, refuse};
use crate::usages::{Places, Wanted, rename};
use crate::{symbols, tokens, uri};

/// A name and the file where the user asks about it.
struct Asked<'s> {
  document: &'s Document,
  index: &'s Index,
  note: &'s Note,
  request: &'s AtPosition,
}

type Answer = Result<Value, Refusal>;

impl Server {
  pub(crate) fn document(&self, uri: &str) -> Result<&Document, Refusal> {
    let document = self.documents.get(uri);
    document.map_or_else(|| refuse(INVALID_PARAMS, "The document is not open"), Ok)
  }

  /// The names of a file, which stay until something changes.
  pub(crate) fn index(&mut self, uri: &str) -> Result<Option<Rc<Index>>, Refusal> {
    if let Some((_, index)) = self.index.as_ref().filter(|(known, _)| known == uri) {
      return Ok(Some(Rc::clone(index)));
    }
    let Some(index) = Index::new(self.document(uri)?, &self.documents).map(Rc::new) else { return Ok(None) };
    self.index = Some((uri.to_owned(), Rc::clone(&index)));
    Ok(Some(index))
  }

  /// Answers about the name at a position. Null if there is none.
  pub(crate) fn name(&mut self, method: &str, params: Value) -> Answer {
    let request: AtPosition = parameters(params)?;
    let Some(index) = self.index(&request.text_document.uri)? else { return Ok(Value::Null) };
    let document = self.document(&request.text_document.uri)?;
    let offset = Lines::new(&document.text, self.encoding).offset(request.position);
    let Some(note) = index.note_at(offset) else { return Ok(Value::Null) };
    let asked = Asked { document, index: &index, note, request: &request };
    match method {
      "hover" => Ok(self.hover(&asked)),
      "definition" => Ok(self.definition(&asked)),
      "references" => Ok(self.references(&asked)),
      "documentHighlight" => Ok(self.highlight(&asked)),
      "prepareRename" => self.prepare_rename(&asked),
      _ => self.rename(&asked),
    }
  }

  fn hover(&self, asked: &Asked<'_>) -> Value {
    let Some(text) = hover::hover(asked.index, asked.note, &self.documents) else { return Value::Null };
    let range = Lines::new(&asked.document.text, self.encoding).range(asked.note.span);
    json!({ "contents": { "kind": "markdown", "value": text }, "range": range })
  }

  /// Null for a name of a standard module, whose file does not exist.
  fn definition(&self, asked: &Asked<'_>) -> Value {
    let find = || {
      let target = asked.note.target?;
      let file = asked.index.file(target)?;
      if peak_std::source(&file).is_some() {
        return None;
      }
      let text = text_of(&file, &self.documents)?;
      let range = Lines::new(&text, self.encoding).range(target);
      Some(json!({ "uri": self.uri(&file), "range": range }))
    };
    find().unwrap_or_default()
  }

  /// The one that the editor uses, if the file is open.
  fn uri(&self, file: &str) -> String {
    let open = self.documents.iter().find(|open| open.identity == file);
    open.map_or_else(|| uri::from_path(file), |open| open.uri.clone())
  }

  fn wanted(&self, asked: &Asked<'_>) -> Option<Wanted> {
    Wanted::new(asked.index, asked.note, asked.document, &self.documents)
  }

  fn references(&self, asked: &Asked<'_>) -> Value {
    let Some(wanted) = self.wanted(asked) else { return Value::Null };
    let declared =
      asked.request.context.as_ref().and_then(|context| context.include_declaration).unwrap_or(true);
    let mut found = Vec::new();
    for (file, spans) in wanted.find(asked.document, &self.documents) {
      let Some(text) = text_of(&file, &self.documents) else { continue };
      let lines = Lines::new(&text, self.encoding);
      let uri = self.uri(&file);
      for span in spans {
        if declared || file != wanted.site.file || span.offset != wanted.site.offset {
          found.push(json!({ "uri": uri, "range": lines.range(span) }));
        }
      }
    }
    json!(found)
  }

  fn highlight(&self, asked: &Asked<'_>) -> Value {
    let lines = Lines::new(&asked.document.text, self.encoding);
    let same = asked.index.notes().filter(|note| {
      note.target.is_some() && note.target == asked.note.target && note.meaning != Meaning::Module
    });
    json!(same.map(|note| json!({ "range": lines.range(note.span) })).collect::<Vec<_>>())
  }

  fn prepare_rename(&self, asked: &Asked<'_>) -> Answer {
    if self.wanted(asked).is_none() {
      return Err((REQUEST_FAILED, format!("'{}' cannot be renamed", asked.note.name).into()));
    }
    Ok(json!(Lines::new(&asked.document.text, self.encoding).range(asked.note.span)))
  }

  fn rename(&self, asked: &Asked<'_>) -> Answer {
    let Some(new) = &asked.request.new_name else { return refuse(INVALID_PARAMS, "Expected a new name") };
    let failed = |message: String| (REQUEST_FAILED, message.into());
    let Some(wanted) = self.wanted(asked) else {
      return Err(failed(format!("'{}' cannot be renamed", asked.note.name)));
    };
    if **new == *wanted.name {
      return Ok(Value::Null);
    }
    let places = rename(&wanted, new, asked.document, &self.documents).map_err(failed)?;
    Ok(json!({ "changes": self.changes(&places, new) }))
  }

  fn changes(&self, places: &Places, new: &str) -> Map<String, Value> {
    let edits = places.iter().filter_map(|(file, spans)| {
      let text = text_of(file, &self.documents)?;
      let lines = Lines::new(&text, self.encoding);
      let edits: Vec<_> =
        spans.iter().map(|&span| json!({ "range": lines.range(span), "newText": new })).collect();
      Some((self.uri(file), json!(edits)))
    });
    edits.collect()
  }

  pub(crate) fn symbols(&mut self, uri: &str) -> Answer {
    let Some(index) = self.index(uri)? else { return Ok(Value::Null) };
    Ok(json!(symbols::symbols(&index, &Lines::new(&index.text, self.encoding))))
  }

  pub(crate) fn colors(&mut self, uri: &str) -> Answer {
    let index = self.index(uri)?;
    let text = &self.document(uri)?.text;
    let data = tokens::tokens(text, index.as_deref(), &Lines::new(text, self.encoding));
    Ok(json!({ "data": data }))
  }
}
