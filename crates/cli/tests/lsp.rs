//! Talks to `peak lsp` as an editor does.

#![expect(clippy::expect_used, clippy::panic, reason = "a wrong answer has to stop the test")]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

struct Editor {
  server: Child,
  input: Option<ChildStdin>,
  messages: Receiver<Value>,
  folder: PathBuf,
}

fn read(output: &mut BufReader<ChildStdout>) -> Option<Value> {
  let mut length = 0;
  loop {
    let mut line = String::new();
    if output.read_line(&mut line).ok()? == 0 {
      return None;
    }
    match line.trim_end().strip_prefix("Content-Length: ") {
      Some(value) => length = value.parse().ok()?,
      None => break,
    }
  }
  let mut body = vec![0; length];
  output.read_exact(&mut body).ok()?;
  serde_json::from_slice(&body).ok()
}

impl Editor {
  fn new(name: &str, encoding: &str) -> Self {
    let folder = std::env::temp_dir().join(format!("peak lsp {name} {}", std::process::id()));
    fs::create_dir_all(&folder).expect("a folder for the test");
    let folder = folder.canonicalize().expect("the folder exists");
    let mut server = Command::new(env!("CARGO_BIN_EXE_peak"))
      .arg("lsp")
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .spawn()
      .expect("the server starts");
    let input = server.stdin.take();
    let mut output = BufReader::new(server.stdout.take().expect("an output"));
    let (sender, messages) = channel();
    thread::spawn(move || {
      while let Some(message) = read(&mut output) {
        if sender.send(message).is_err() {
          break;
        }
      }
    });
    let mut editor = Self { server, input, messages, folder };
    let result = editor.request(
      "initialize",
      &json!({
        "capabilities": { "general": { "positionEncodings": [encoding] } },
      }),
    );
    assert_eq!(result["result"]["capabilities"]["positionEncoding"], encoding);
    editor.notify("initialized", &json!({}));
    editor
  }

  fn send(&mut self, message: &Value) {
    let body = message.to_string();
    let input = self.input.as_mut().expect("the input is open");
    write!(input, "Content-Length: {}\r\n\r\n{body}", body.len()).expect("the server reads");
  }

  fn notify(&mut self, method: &str, params: &Value) {
    self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
  }

  fn next(&self) -> Value {
    self.messages.recv_timeout(Duration::from_secs(20)).expect("a message")
  }

  /// The answer, without the notifications that come before.
  fn request(&mut self, method: &str, params: &Value) -> Value {
    self.send(&json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params }));
    loop {
      let message = self.next();
      if message["id"] == 7 {
        return message;
      }
    }
  }

  fn uri(&self, file: &str) -> String {
    format!("file://{}/{file}", self.folder.display()).replace(' ', "%20")
  }

  fn write(&self, file: &str, text: &str) {
    fs::write(self.folder.join(file), text).expect("the file is written");
  }

  fn open(&mut self, file: &str, text: &str) {
    let uri = self.uri(file);
    let document = json!({ "uri": uri, "languageId": "peak", "version": 1, "text": text });
    self.notify("textDocument/didOpen", &json!({ "textDocument": document }));
  }

  fn change(&mut self, file: &str, version: i64, text: &str) {
    let document = json!({ "uri": self.uri(file), "version": version });
    let changes = json!([{ "text": text }]);
    self.notify("textDocument/didChange", &json!({ "textDocument": document, "contentChanges": changes }));
  }

  fn about(&self, file: &str) -> Value {
    json!({ "textDocument": { "uri": self.uri(file) } })
  }

  /// Waits until the editor shows these errors: line, character and code.
  fn expect(&self, file: &str, version: Option<i64>, errors: &[(u64, u64, &str)]) {
    let uri = self.uri(file);
    let mut last = Value::Null;
    while let Ok(message) = self.messages.recv_timeout(Duration::from_secs(10)) {
      let params = &message["params"];
      if params["uri"] != uri || params["version"].as_i64() != version {
        continue;
      }
      let shown = params["diagnostics"].as_array().expect("a list");
      let same = shown.len() == errors.len()
        && shown.iter().zip(errors).all(|(shown, (line, character, code))| {
          let start = &shown["range"]["start"];
          start["line"] == *line && start["character"] == *character && shown["code"] == *code
        });
      if same {
        return;
      }
      last = message;
    }
    panic!("expected {errors:?} in {file}, and the last message was {last}");
  }
}

impl Drop for Editor {
  fn drop(&mut self) {
    drop(self.input.take());
    let _ = self.server.wait();
    let _ = fs::remove_dir_all(&self.folder);
  }
}

#[test]
fn errors_while_typing() {
  let mut editor = Editor::new("typing", "utf-16");
  editor.open("new.peak", "let a = \"😀\" + b;\nlet c: int = \"\";\n");
  editor.expect("new.peak", Some(1), &[(0, 15, "C001"), (1, 15, "C241")]);
  editor.change("new.peak", 2, "let a = ;\n");
  editor.expect("new.peak", Some(2), &[(0, 8, "C104")]);
  // Only the last change matters.
  for version in 3..40 {
    editor.change("new.peak", version, "let a = b;\n");
  }
  editor.change("new.peak", 40, "let a = 1;\n");
  editor.expect("new.peak", Some(40), &[]);
}

#[test]
fn units_of_the_editor() {
  let mut editor = Editor::new("units", "utf-8");
  editor.open("a.peak", "let a = \"😀\" + b;\n");
  editor.expect("a.peak", Some(1), &[(0, 17, "C001")]);
}

#[test]
fn files_that_import_others() {
  let mut editor = Editor::new("imports", "utf-16");
  editor.write("lib.peak", "export fn one() -> int { return 1; }\n");
  let program = "from \"./lib.peak\" import { one };\nlet a = one();\n";
  editor.write("main.peak", program);
  editor.open("main.peak", program);
  editor.expect("main.peak", Some(1), &[]);
  // The text that is not saved is the one that counts.
  editor.open("lib.peak", "export fn two() -> int { return 1; }\n");
  editor.expect("main.peak", Some(1), &[(0, 27, "C308")]);
  let closed = editor.about("lib.peak");
  editor.notify("textDocument/didClose", &closed);
  editor.expect("main.peak", Some(1), &[]);
  // An error in a file that is not open appears in that file.
  editor.write("lib.peak", "export fn one() -> int { return x; }\n");
  let saved = editor.about("main.peak");
  editor.notify("textDocument/didSave", &saved);
  editor.expect("lib.peak", None, &[(0, 32, "C001")]);
  editor.notify("textDocument/didClose", &saved);
  editor.expect("lib.peak", None, &[]);
}

#[test]
fn format() {
  let mut editor = Editor::new("format", "utf-16");
  editor.open("a.peak", "let a = 1;\nlet  b=x;\nlet c = 3;\n");
  let about = editor.about("a.peak");
  let answer = editor.request("textDocument/formatting", &about);
  let range = json!({ "start": { "line": 1, "character": 0 }, "end": { "line": 2, "character": 0 } });
  assert_eq!(answer["result"], json!([{ "range": range, "newText": "let b = x;\n" }]));
  editor.change("a.peak", 2, "let a = 1;\n");
  assert_eq!(editor.request("textDocument/formatting", &about)["result"], json!([]));
  editor.change("a.peak", 3, "let  a = ;\n");
  assert_eq!(editor.request("textDocument/formatting", &about)["result"], Value::Null);
  // An import that does not exist is not a problem for the format.
  editor.change("a.peak", 4, "from \"./no.peak\" import { a };\nlet  b = 1;\n");
  assert_eq!(editor.request("textDocument/formatting", &about)["result"][0]["newText"], "let b = 1;\n");
}

#[test]
fn wrong_messages_and_the_end() {
  let mut editor = Editor::new("end", "utf-16");
  assert_eq!(editor.request("textDocument/none", &json!({}))["error"]["code"], -32601);
  assert_eq!(editor.request("textDocument/formatting", &json!({}))["error"]["code"], -32602);
  assert_eq!(editor.request("initialize", &json!({}))["error"]["code"], -32600);
  editor.notify("textDocument/didOpen", &json!([]));
  editor.notify("$/unknown", &json!({}));
  assert_eq!(editor.request("shutdown", &Value::Null)["result"], Value::Null);
  editor.notify("exit", &Value::Null);
  assert!(editor.server.wait().expect("the server ends").success());
}
