//! Reads the messages of the editor and answers them.

use std::io::BufRead;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::Sender;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::changes;
use crate::checking;
use crate::documents::Documents;
use crate::position::Encoding;
use crate::protocol::{Changed, InDocument, Message, Opened};
use crate::transport::{Client, read};

const PARSE_ERROR: i32 = -32700;
const INVALID_REQUEST: i32 = -32600;
const METHOD_NOT_FOUND: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;
const INTERNAL_ERROR: i32 = -32603;
const NOT_INITIALIZED: i32 = -32002;

/// Why a request has no result.
type Refusal = (i32, &'static str);

struct Server {
  client: Client,
  encoding: Encoding,
  documents: Documents,
  /// The thread that checks. None before `initialize`.
  checker: Option<Sender<Documents>>,
  /// The editor can tell which files change on the disk.
  watches: bool,
  /// After `shutdown`, only `exit` is valid.
  closing: bool,
}

pub(crate) fn run(input: &mut dyn BufRead, client: Client) -> bool {
  let mut server = Server {
    client,
    encoding: Encoding::default(),
    documents: Documents::default(),
    checker: None,
    watches: false,
    closing: false,
  };
  while let Ok(Some(body)) = read(input) {
    let Ok(message) = serde_json::from_slice::<Message>(&body) else {
      server.client.refuse(&Value::Null, PARSE_ERROR, "Expected a message");
      continue;
    };
    // Without a method it is an answer, and no answer matters.
    let Some(method) = message.method else { continue };
    if method == "exit" {
      return server.closing;
    }
    match message.id {
      Some(id) => match server.request(&method, message.params) {
        Ok(result) => server.client.answer(&id, &result),
        Err((code, message)) => server.client.refuse(&id, code, message),
      },
      None => server.notification(&method, message.params),
    }
  }
  false
}

fn parameters<T: DeserializeOwned>(params: Value) -> Result<T, Refusal> {
  serde_json::from_value(params).map_err(|_| (INVALID_PARAMS, "Wrong parameters"))
}

impl Server {
  fn request(&mut self, method: &str, params: Value) -> Result<Value, Refusal> {
    match method {
      _ if self.closing => Err((INVALID_REQUEST, "The server is closing")),
      "initialize" => self.initialize(&params),
      _ if self.checker.is_none() => Err((NOT_INITIALIZED, "Expected 'initialize'")),
      "shutdown" => {
        self.closing = true;
        Ok(Value::Null)
      }
      "textDocument/formatting" => self.format(&parameters::<InDocument>(params)?.text_document.uri),
      _ => Err((METHOD_NOT_FOUND, "Unknown method")),
    }
  }

  fn initialize(&mut self, params: &Value) -> Result<Value, Refusal> {
    if self.checker.is_some() {
      return Err((INVALID_REQUEST, "The server has already started"));
    }
    let capabilities = &params["capabilities"];
    let encodings = capabilities["general"]["positionEncodings"].as_array();
    if encodings.is_some_and(|known| known.iter().any(|name| name == Encoding::Utf8.name())) {
      self.encoding = Encoding::Utf8;
    }
    self.watches =
      capabilities["workspace"]["didChangeWatchedFiles"]["dynamicRegistration"].as_bool().unwrap_or_default();
    let checker = checking::start(self.client.clone(), self.encoding);
    self.checker = Some(checker.map_err(|_| (INTERNAL_ERROR, "Cannot create a thread"))?);
    Ok(json!({
      "capabilities": {
        "positionEncoding": self.encoding.name(),
        // Each change brings the whole text.
        "textDocumentSync": { "openClose": true, "change": 1, "save": true },
        "documentFormattingProvider": true,
      },
      "serverInfo": { "name": "peak", "version": env!("CARGO_PKG_VERSION") },
    }))
  }

  /// A notification has no answer, so a wrong one is ignored.
  fn notification(&mut self, method: &str, params: Value) {
    if self.checker.is_none() || self.closing {
      return;
    }
    let done = match method {
      "initialized" => {
        self.watch();
        return;
      }
      "textDocument/didOpen" => parameters::<Opened>(params).map(|Opened { text_document: opened }| {
        self.documents.open(opened.uri, opened.version, opened.text);
      }),
      "textDocument/didChange" => parameters::<Changed>(params).map(|mut changed| {
        if let Some(last) = changed.content_changes.pop() {
          self.documents.change(&changed.text_document.uri, changed.text_document.version, last.text);
        }
      }),
      "textDocument/didClose" => {
        parameters::<InDocument>(params).map(|closed| self.documents.close(&closed.text_document.uri))
      }
      "textDocument/didSave" => {
        parameters::<InDocument>(params).map(|saved| self.documents.save(&saved.text_document.uri))
      }
      "workspace/didChangeWatchedFiles" => Ok(()),
      _ => return,
    };
    if let (Ok(()), Some(checker)) = (done, &self.checker) {
      // It only fails if the thread is gone, and then there are no errors to show.
      let _ = checker.send(self.documents.clone());
    }
  }

  /// Asks for the changes that other programs make, such as `peak install`.
  fn watch(&self) {
    if self.watches {
      let watchers = ["**/*.peak", "**/peak.toml", "**/peak.lock"].map(|glob| json!({ "globPattern": glob }));
      let registration = json!({
        "id": "files",
        "method": "workspace/didChangeWatchedFiles",
        "registerOptions": { "watchers": watchers },
      });
      let params = json!({ "registrations": [registration] });
      self.client.request("watch", "client/registerCapability", &params);
    }
  }

  /// The changes that give the format. Null while the file has syntax errors,
  /// which the editor already shows.
  fn format(&self, uri: &str) -> Result<Value, Refusal> {
    let document = self.documents.get(uri).ok_or((INVALID_PARAMS, "The document is not open"))?;
    let formatted = catch_unwind(AssertUnwindSafe(|| {
      let mut files = self.documents.files(document);
      let loaded = peak_syntax::load_modules(document.source(), &mut files, peak_std::source);
      loaded.root_is_valid.then(|| peak_format::format_script(&document.text).ok()).flatten()
    }));
    match formatted {
      Ok(None) => Ok(Value::Null),
      Ok(Some(text)) => {
        let edits: Vec<_> = changes::between(&document.text, &text, self.encoding).into_iter().collect();
        Ok(json!(edits))
      }
      Err(_) => Err((INTERNAL_ERROR, "The formatter stopped. This is a bug of Peak")),
    }
  }
}
