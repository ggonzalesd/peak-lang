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
    // The root of a project, whatever the folders around it have.
    fs::create_dir_all(folder.join(".git")).expect("a folder for the test");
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
  editor.expect("new.peak", Some(1), &[(0, 15, "C001"), (1, 13, "C241")]);
  editor.change("new.peak", 2, "let a = ;\n");
  editor.expect("new.peak", Some(2), &[(0, 8, "C104")]);
  // Only the last change matters.
  for version in 3..40 {
    editor.change("new.peak", version, "let a = b;\n");
  }
  editor.change("new.peak", 40, "let a = 1;\n");
  editor.expect("new.peak", Some(40), &[(0, 4, "W005")]);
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
  let program = "from \"./lib.peak\" import { one };\nlet _a = one();\n";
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

const LIBRARY: &str =
  "/** Finds one.\n * @param id - Its number. */\nexport fn find(id: int) -> int {\n  return id;\n}\n";
const PROGRAM: &str =
  "from \"./lib.peak\" import { find, find as look };\nlet a = find(1);\nlet b = look(id: a);\n";

impl Editor {
  fn at(&self, file: &str, line: u32, character: u32) -> Value {
    json!({ "textDocument": { "uri": self.uri(file) }, "position": { "line": line, "character": character } })
  }

  /// The places of an answer, as file, line and character.
  fn places(&self, answer: &Value) -> Vec<(String, u64, u64)> {
    let start = |place: &Value| {
      let uri = place["uri"].as_str().unwrap_or_default();
      let file = uri.rsplit('/').next().unwrap_or_default().to_owned();
      let start = &place["range"]["start"];
      (file, start["line"].as_u64().unwrap_or(99), start["character"].as_u64().unwrap_or(99))
    };
    match &answer["result"] {
      Value::Array(places) => places.iter().map(start).collect(),
      Value::Null => Vec::new(),
      place => vec![start(place)],
    }
  }
}

#[test]
fn names() {
  let mut editor = Editor::new("names", "utf-16");
  editor.write("lib.peak", LIBRARY);
  editor.write("main.peak", PROGRAM);
  editor.open("main.peak", PROGRAM);
  let call = editor.at("main.peak", 1, 9);
  let text = "```peak\nexport fn find(id: int) -> int\n```\n\nFinds one.\n\n*@param* `id` — Its number.";
  assert_eq!(editor.request("textDocument/hover", &call)["result"]["contents"]["value"], text);
  let variable = editor.at("main.peak", 2, 17);
  let shown = editor.request("textDocument/hover", &variable);
  assert_eq!(shown["result"]["contents"]["value"], "```peak\nlet a: int\n```");
  let here = |file: &str, line, character| (file.to_owned(), line, character);
  let answer = editor.request("textDocument/definition", &call);
  assert_eq!(editor.places(&answer), [here("lib.peak", 2, 10)]);
  let parameter = editor.at("main.peak", 2, 14);
  let answer = editor.request("textDocument/definition", &parameter);
  assert_eq!(editor.places(&answer), [here("lib.peak", 2, 15)]);
  let answer = editor.request("textDocument/references", &call);
  let expected =
    [here("lib.peak", 2, 10), here("main.peak", 0, 27), here("main.peak", 0, 33), here("main.peak", 1, 8)];
  assert_eq!(editor.places(&answer), expected);
  let blank = editor.at("main.peak", 1, 6);
  assert_eq!(editor.request("textDocument/hover", &blank)["result"], Value::Null);
}

#[test]
fn rename() {
  let mut editor = Editor::new("rename", "utf-16");
  editor.write("lib.peak", LIBRARY);
  editor.open("main.peak", PROGRAM);
  let mut ask = |line, character, name: &str| {
    let mut params = editor.at("main.peak", line, character);
    params["newName"] = json!(name);
    let answer = editor.request("textDocument/rename", &params);
    let count = |file: &str| answer["result"]["changes"][editor.uri(file)].as_array().map_or(0, Vec::len);
    (
      count("lib.peak"),
      count("main.peak"),
      answer["error"]["message"].as_str().unwrap_or_default().to_owned(),
    )
  };
  assert_eq!(ask(1, 9, "search"), (1, 3, String::new()));
  // An alias only exists in its file.
  assert_eq!(ask(2, 9, "search"), (0, 2, String::new()));
  assert_eq!(ask(1, 4, "c"), (0, 2, String::new()));
  assert!(ask(1, 4, "for").2.contains("not a valid name"));
  // The other variable would take its place.
  let hidden = "let one = 1;\nfn f(two: int) -> int { return one + two; }\n";
  editor.change("main.peak", 2, hidden);
  let mut params = editor.at("main.peak", 0, 4);
  params["newName"] = json!("two");
  let answer = editor.request("textDocument/rename", &params);
  assert!(answer["error"]["message"].as_str().is_some_and(|text| text.contains("would change what")));
}

#[test]
fn outline_and_colors() {
  let mut editor = Editor::new("outline", "utf-16");
  let text = "struct P { x: int }\n// Two\nimpl P {\n  fn get(this) -> int { return this.x; }\n}\n\
              describe \"d\" {\n  test \"t\" { assert(true); }\n}\nlet broken = ;\n";
  editor.open("a.peak", text);
  let about = editor.about("a.peak");
  let answer = editor.request("textDocument/documentSymbol", &about);
  let names = |list: &Value| -> Vec<String> {
    let list = list.as_array().into_iter().flatten();
    list.map(|symbol| symbol["name"].as_str().unwrap_or_default().to_owned()).collect()
  };
  let symbols = &answer["result"];
  assert_eq!(names(symbols), ["P", "P.get", "d"]);
  assert_eq!(names(&symbols[0]["children"]), ["x"]);
  assert_eq!(names(&symbols[2]["children"]), ["t"]);
  assert_eq!(symbols[0]["range"]["end"], json!({ "line": 0, "character": 19 }));
  let colors = editor.request("textDocument/semanticTokens/full", &about);
  // struct, P, x and int.
  let first = json!([0, 0, 6, 3, 0, 0, 7, 1, 6, 0, 0, 4, 1, 13, 0, 0, 3, 3, 5, 2]);
  let data = colors["result"]["data"].as_array().expect("the colors");
  assert_eq!(json!(data[..20]), first);
}

/// The names that are offered at `|`, without the words of the language.
fn offered(editor: &mut Editor, version: i64, before: &str, code: &str) -> Vec<String> {
  let text = format!("{before}{code}");
  let at = text.find('|').expect("a cursor");
  editor.change("main.peak", version, &text.replacen('|', "", 1));
  let line = text[..at].matches('\n').count() as u32;
  let character = at - text[..at].rfind('\n').map_or(0, |found| found + 1);
  let mut position = editor.at("main.peak", line, character as u32);
  position["context"] = json!({ "triggerKind": 1 });
  let answer = editor.request("textDocument/completion", &position);
  let items = answer["result"].as_array().cloned().unwrap_or_default();
  let own = items.iter().filter(|item| !item["sortText"].as_str().unwrap_or_default().starts_with('4'));
  own.map(|item| item["label"].as_str().unwrap_or_default().to_owned()).collect()
}

const SHOP: &str = "from \"./lib.peak\" import { find };
struct User { id: int, name: string, private code: int }
enum Role { Admin, Guest(int) }
impl User {
  /** Says hello. @param
   * @param times - How many. */
  fn greet(this, times: int = 1) -> string { return this.name; }
  static fn zero() -> int { return 0; }
}
fn show(user: User, role: Role) -> void {
  ";

#[test]
fn completion() {
  let mut editor = Editor::new("completion", "utf-16");
  editor.write("lib.peak", LIBRARY);
  editor.open("main.peak", "");
  let cases: [(&str, &[&str]); 16] = [
    // With and without the end of the statement.
    ("let a = user.|;\n}\n", &["id", "name", "greet", "to_readonly"]),
    ("user.|\n}\n", &["id", "name", "greet", "to_readonly"]),
    ("user.gr|\n  let b = 1;\n}\n", &["id", "name", "greet", "to_readonly"]),
    ("find(user.|\n}\n", &["id", "name", "greet", "to_readonly"]),
    ("if user.|\n}\n", &["id", "name", "greet", "to_readonly"]),
    ("let t = \"{user.|\n}\n", &["id", "name", "greet", "to_readonly"]),
    ("User.|\n}\n", &["zero"]),
    ("let r = Role.|\n}\n", &["Admin", "Guest"]),
    ("match role { .| }\n}\n", &["Admin", "Guest"]),
    ("let u: |\n}\n", &["User", "Role"]),
    ("}\nfrom \"./lib.peak\" import { | };\n", &["find"]),
    ("}\nfrom \"./|", &["./lib.peak"]),
    ("let |\n}\n", &[]),
    ("// user.|\n}\n", &[]),
    ("/* user.| */\n}\n", &[]),
    ("/** user.|", &[]),
  ];
  for (version, (code, expected)) in (2..).zip(cases) {
    let found = offered(&mut editor, version, SHOP, code);
    assert_eq!(found, expected, "{code}");
  }
  let found = offered(&mut editor, 90, SHOP, "find(|)\n}\n");
  for name in ["user", "role", "find", "show", "User"] {
    assert!(found.iter().any(|found| found == name), "{name} in {found:?}");
  }
}

#[test]
fn signature_help() {
  let mut editor = Editor::new("signature", "utf-16");
  editor.write("lib.peak", LIBRARY);
  let text = format!("{SHOP}user.greet(\n}}\nfrom \"std/math\" import {{ pow }};\nlet a = pow(2, \n");
  editor.open("main.peak", &text);
  let mut position = editor.at("main.peak", 10, 13);
  position["context"] = json!({ "triggerKind": 1, "isRetrigger": false });
  let answer = editor.request("textDocument/signatureHelp", &position);
  let shown = &answer["result"]["signatures"][0];
  assert_eq!(shown["label"], "fn greet(this, times: int = 1) -> string");
  assert_eq!(shown["documentation"]["value"], "Says hello. @param");
  let comment = json!({ "kind": "markdown", "value": "How many." });
  assert_eq!(shown["parameters"], json!([{ "label": [15, 29], "documentation": comment }]));
  let position = editor.at("main.peak", 13, 15);
  let answer = editor.request("textDocument/signatureHelp", &position);
  let shown = &answer["result"]["signatures"][0];
  assert_eq!(shown["label"], "export native fn pow(x: float, exponent: float) -> float");
  assert_eq!(answer["result"]["activeParameter"], 1);
  // The standard library has no file, but its text is known.
  editor.change("main.peak", 2, "from \"std/math\" import { pow };\nlet a = pow(2, 3);\n");
  let position = editor.at("main.peak", 1, 9);
  let hover = editor.request("textDocument/hover", &position);
  assert!(hover["result"]["contents"]["value"].as_str().is_some_and(|text| text.contains("exponent: float")));
}

#[test]
fn completion_of_added_methods() {
  let mut editor = Editor::new("added", "utf-16");
  editor.write("far.peak", "export impl bool { fn far(this) -> bool { return this; } }");
  editor.write(
    "lib.peak",
    "import \"./far.peak\";\nexport const ready = true.far();\nfn hidden() -> int { return 1; }",
  );
  editor.open("main.peak", "");
  let own =
    "impl bool { private fn own(this) -> int { return 1; } fn flip(this) -> bool { return !this; } }\n";
  assert_eq!(offered(&mut editor, 2, own, "let a = true;\nlet b = a.|;\n"), ["flip", "to_string"]);
  let far = "from \"./lib.peak\" import { ready };\n";
  assert_eq!(offered(&mut editor, 3, far, "let b = ready.|;\n"), ["to_string"]);
  let near = "import \"./far.peak\";\n";
  assert_eq!(offered(&mut editor, 4, near, "let b = true;\nlet c = b.|;\n"), ["far", "to_string"]);
  let task = "async fn one() -> int ! string { return 1; }\n";
  let names = ["map", "map_ok", "map_err", "and_then", "cancel", "detach"];
  assert_eq!(offered(&mut editor, 5, task, "let b = one().|;\n"), names);
}

#[test]
fn whole_modules() {
  let mut editor = Editor::new("modules", "utf-16");
  editor.write(
    "lib.peak",
    "export const ready = true;\nexport struct Point { x: int }\nfn hidden() -> int { return 1; }",
  );
  editor.open("main.peak", "");
  let before = "import \"./lib.peak\" as lib;\n";
  assert_eq!(offered(&mut editor, 2, before, "let b = lib.|;\n"), ["ready", "Point"]);
  assert_eq!(offered(&mut editor, 3, before, "fn f(a: lib.|) -> void {}\n"), ["ready", "Point"]);
  editor.change("main.peak", 4, "import \"./lib.peak\" as lib;\nlet a = lib.ready;\nlet b = lib.ready;\n");
  let mut position = editor.at("main.peak", 1, 13);
  position["newName"] = json!("done");
  let edits = editor.request("textDocument/rename", &position);
  let changes = edits["result"]["changes"].as_object().expect("the changes");
  let main = changes.iter().find(|(uri, _)| uri.ends_with("main.peak")).expect("the changes of the file").1;
  assert_eq!(main.as_array().map(Vec::len), Some(2));
  assert_eq!(main[0]["range"]["start"], json!({ "line": 1, "character": 12 }));
  assert_eq!(changes.len(), 2);
}

#[test]
fn documentation() {
  let mut editor = Editor::new("documentation", "utf-16");
  let text = "/** @deprecated Use `new`. */\nfn old() -> int { return 1; }\nlet a = old();\n\
              /**\n * Adds.\n * @param x - One.\n * @example\n * add(1)\n */\nfn add(x: int) -> int { return x; }\n\
              let b = [add(2)].first();\nlet c = int.parse(\"1\");\n";
  editor.open("main.peak", text);
  editor.expect("main.peak", Some(1), &[(2, 4, "W005"), (2, 8, "W001"), (10, 4, "W005"), (11, 4, "W005")]);
  let mut hover = |line, character| {
    let position = editor.at("main.peak", line, character);
    let answer = editor.request("textDocument/hover", &position);
    answer["result"]["contents"]["value"].as_str().unwrap_or_default().to_owned()
  };
  assert_eq!(hover(2, 9), "```peak\nfn old() -> int\n```\n\n**@deprecated** — Use `new`.");
  let example = "Adds.\n\n*@param* `x` — One.\n\n*@example*\n```peak\nadd(1)\n```";
  assert_eq!(hover(10, 10), format!("```peak\nfn add(x: int) -> int\n```\n\n{example}"));
  assert_eq!(hover(9, 7), "```peak\nx: int\n```\n\nOne.");
  // What the language gives has its own text.
  assert!(hover(10, 18).contains("The first element"));
  assert!(hover(11, 13).contains("Reads a number"));
  // An editor crosses out the ones that are deprecated.
  let about = editor.about("main.peak");
  let colors = editor.request("textDocument/semanticTokens/full", &about);
  let data = colors["result"]["data"].as_array().expect("the colors");
  assert!(data.chunks(5).any(|token| token[3] == 11 && token[4] == 4), "{data:?}");
  let position = editor.at("main.peak", 2, 8);
  let items = editor.request("textDocument/completion", &position);
  let old = items["result"].as_array().into_iter().flatten().find(|item| item["label"] == "old");
  assert_eq!(old.map(|item| &item["tags"]), Some(&json!([1])));
}

#[test]
fn macros() {
  let mut editor = Editor::new("macros", "utf-16");
  let library = "/** Writes a tree. */\nexport macro tree: data {\n  fn null() -> int { return 0; }\n  \
                 fn value<T>(_v: T) -> int { return 1; }\n  fn list(_i: int[]) -> int { return 2; }\n  \
                 fn object(_f: (string, int)[]) -> int { return 3; }\n}\n";
  editor.write("lib.peak", library);
  editor.open("main.peak", "");
  let before = "from \"./lib.peak\" import { tree };\nlet name = 1;\n";
  assert_eq!(offered(&mut editor, 2, before, "let b = #|;\n"), ["tree"]);
  assert!(offered(&mut editor, 3, before, "let b = #tree { a: n| };\n").contains(&"name".to_owned()));
  assert!(
    offered(&mut editor, 4, before, "let b = |;\n").iter().all(|name| !["tree", "list"].contains(&&**name))
  );
  assert_eq!(offered(&mut editor, 5, "", "from \"./lib.peak\" import { | };\n"), ["tree"]);
  editor.change("main.peak", 6, &format!("{before}let b = #tree {{ name, a: [name, #tree null] }};\n"));
  editor.expect("main.peak", Some(6), &[(2, 4, "W005")]);
  let position = editor.at("main.peak", 2, 10);
  let answer = editor.request("textDocument/hover", &position);
  let shown = answer["result"]["contents"]["value"].as_str().unwrap_or_default();
  assert!(shown.contains("macro tree: data") && shown.contains("Writes a tree."), "{shown}");
  let here = |file: &str, line, character| (file.to_owned(), line, character);
  let answer = editor.request("textDocument/definition", &position);
  assert_eq!(editor.places(&answer), [here("lib.peak", 1, 13)]);
  let answer = editor.request("textDocument/references", &position);
  let uses =
    [here("lib.peak", 1, 13), here("main.peak", 0, 27), here("main.peak", 2, 9), here("main.peak", 2, 33)];
  assert_eq!(editor.places(&answer), uses);
  let mut params = position.clone();
  params["newName"] = json!("plant");
  let changes = editor.request("textDocument/rename", &params)["result"]["changes"].clone();
  let count = |file: &str| changes[editor.uri(file)].as_array().map_or(0, Vec::len);
  assert_eq!((count("lib.peak"), count("main.peak")), (1, 3), "{changes}");
  // The short key is a variable too.
  let variable = editor.at("main.peak", 2, 17);
  let answer = editor.request("textDocument/hover", &variable);
  assert_eq!(answer["result"]["contents"]["value"], "```peak\nlet name: int\n```");
}

#[test]
fn shows_the_fields_of_a_record_without_a_name() {
  let mut editor = Editor::new("shapes", "utf-16");
  let source = "let sizes = record {\n  small: 2,\n  names: [\"a\", \"b\"].to_readonly()\n};\nconsole.log(sizes.small);\n";
  editor.open("main.peak", source);
  let position = editor.at("main.peak", 0, 5);
  let answer = editor.request("textDocument/hover", &position);
  let shown = "```peak\nlet sizes: record { names: readonly string[], small: int }\n```";
  assert_eq!(answer["result"]["contents"]["value"], shown);
}
