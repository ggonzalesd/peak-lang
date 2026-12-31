//! The thread that checks the open files after each change.

use std::collections::BTreeSet;
use std::io;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use crate::documents::Documents;
use crate::position::Encoding;
use crate::problems::{ByFile, check, join};
use crate::protocol::{Problem, Problems};
use crate::transport::Client;
use crate::uri;

/// Keys that are closer than this are checked together.
const PAUSE: Duration = Duration::from_millis(30);

/// Starts the thread. It ends when nobody can send more documents.
pub(crate) fn start(client: Client, encoding: Encoding) -> io::Result<Sender<Documents>> {
  let (sender, changes) = channel();
  let worker = Worker { client, encoding, changes, shown: BTreeSet::new() };
  thread::Builder::new().stack_size(peak_syntax::STACK_SIZE).spawn(move || worker.run())?;
  Ok(sender)
}

struct Worker {
  client: Client,
  encoding: Encoding,
  changes: Receiver<Documents>,
  /// The files that have errors in the editor.
  shown: BTreeSet<String>,
}

impl Worker {
  fn run(mut self) {
    let mut next = self.changes.recv().ok();
    while let Some(mut documents) = next {
      while let Ok(newer) = self.changes.recv_timeout(PAUSE) {
        documents = newer;
      }
      next = self.round(&documents).or_else(|| self.changes.recv().ok());
    }
  }

  /// Checks every open file, because a change can break the ones that import
  /// it. Stops if there are newer documents, and gives them.
  fn round(&mut self, documents: &Documents) -> Option<Documents> {
    let mut all: Vec<ByFile> = Vec::new();
    for document in documents.iter() {
      if let Ok(newer) = self.changes.try_recv() {
        return Some(newer);
      }
      all.push(check(document, documents, self.encoding));
      // The file that the user writes does not wait for the others.
      if let [first] = &all[..] {
        self.publish(documents, &document.identity, first.get(&document.identity).map_or(&[], |own| own));
      }
    }
    if let Ok(newer) = self.changes.try_recv() {
      return Some(newer);
    }
    let found = join(all);
    for (file, problems) in &found {
      self.publish(documents, file, problems);
    }
    for file in self.shown.clone() {
      if !found.contains_key(&file) {
        self.publish(documents, &file, &[]);
      }
    }
    None
  }

  fn publish(&mut self, documents: &Documents, file: &str, problems: &[Problem]) {
    if problems.is_empty() {
      self.shown.remove(file);
    } else {
      self.shown.insert(file.to_owned());
    }
    let mut open = documents.iter().filter(|document| document.identity == file).peekable();
    if open.peek().is_none() {
      self.send(&uri::from_path(file), None, problems);
    }
    for document in open {
      self.send(&document.uri, Some(document.version), problems);
    }
  }

  fn send(&self, uri: &str, version: Option<i64>, diagnostics: &[Problem]) {
    self.client.notify("textDocument/publishDiagnostics", &Problems { uri, version, diagnostics });
  }
}
