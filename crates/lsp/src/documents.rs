//! The files that are open in the editor, with their text.

use std::fs;
use std::sync::Arc;

use peak_project::{Files, Project, identity};
use peak_source::Source;

use crate::uri;

/// Cheap to clone, to check it in another thread.
#[derive(Clone)]
pub(crate) struct Document {
  /// As the editor writes it.
  pub uri: String,
  pub path: String,
  /// Equal for two paths of the same file.
  pub identity: String,
  pub version: i64,
  pub text: Arc<str>,
}

impl Document {
  /// A file that is not open.
  pub(crate) fn from_disk(identity: String) -> Option<Self> {
    let text = fs::read_to_string(&identity).ok()?.into();
    Some(Self { uri: uri::from_path(&identity), path: identity.clone(), identity, version: 0, text })
  }

  pub(crate) fn with_text(&self, text: &str) -> Self {
    Self { text: text.into(), ..self.clone() }
  }

  /// The file as the first one of a program.
  pub(crate) fn source(&self) -> Source {
    Source {
      path: self.path.clone(),
      identity: self.identity.clone(),
      text: self.text.as_bytes().to_vec(),
      tests: true,
    }
  }
}

#[derive(Clone, Default)]
pub(crate) struct Documents(Vec<Document>);

impl Documents {
  pub(crate) fn iter(&self) -> impl Iterator<Item = &Document> {
    self.0.iter()
  }

  pub(crate) fn get(&self, uri: &str) -> Option<&Document> {
    self.0.iter().find(|document| document.uri == uri)
  }

  pub(crate) fn open(&mut self, uri: String, version: i64, text: String) {
    self.close(&uri);
    let path = uri::to_path(&uri).unwrap_or_else(|| uri.clone());
    let identity = identity(&path);
    self.0.insert(0, Document { uri, path, identity, version, text: text.into() });
  }

  /// The document that changed last is the first one to be checked.
  pub(crate) fn change(&mut self, uri: &str, version: i64, text: String) {
    if let Some(at) = self.0.iter().position(|document| document.uri == uri) {
      let mut document = self.0.remove(at);
      document.version = version;
      document.text = text.into();
      self.0.insert(0, document);
    }
  }

  /// Puts a document in the place of the one with its file.
  pub(crate) fn replace(&mut self, document: Document) {
    self.0.retain(|other| other.identity != document.identity);
    self.0.push(document);
  }

  pub(crate) fn close(&mut self, uri: &str) {
    self.0.retain(|document| document.uri != uri);
  }

  /// A new file gets its identity when it is saved.
  pub(crate) fn save(&mut self, uri: &str) {
    if let Some(document) = self.0.iter_mut().find(|document| document.uri == uri) {
      document.identity = identity(&document.path);
    }
  }

  /// What a program that starts in a document can open. Reads each peak.toml
  /// again, because it could have changed.
  pub(crate) fn files(&self, root: &Document) -> Files {
    let mut files = Files::new(Project::new());
    files.unsaved = self.iter().map(|open| (open.identity.clone(), Arc::clone(&open.text))).collect();
    files.project.start(root.path.as_ref());
    files
  }
}
