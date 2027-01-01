//! Tests of loading, and of the tree that the parser builds.

use peak_source::{Loader, OpenError, Source};

use super::{Export, Loaded, find_export, load_modules};
use crate::ast::{Expr, ExprKind, ItemKind, Module, StatementKind, Transfer, Tree};

struct Memory(&'static [(&'static str, &'static str)]);

impl Loader for Memory {
  fn open(&mut self, _: &str, path: &str) -> Result<Source, OpenError> {
    let found = self.0.iter().find(|(name, _)| *name == path).ok_or(OpenError::Missing)?;
    Ok(source(found.0, found.1.as_bytes()))
  }
}

fn source(path: &str, text: &[u8]) -> Source {
  Source {
    path: path.to_owned(),
    identity: path.to_owned(),
    text: text.to_vec(),
    tests: false,
    open_end: false,
  }
}

fn std(name: &str) -> Option<&'static str> {
  (name == "std/prelude" || name == "std/data").then_some("")
}

fn load(text: &str, files: &'static [(&'static str, &'static str)]) -> peak_source::Result<Tree> {
  let mut loaded = load_all(text, files);
  if loaded.problems.is_empty() { Ok(loaded.tree) } else { Err(Box::new(loaded.problems.remove(0))) }
}

fn load_all(text: &str, files: &'static [(&'static str, &'static str)]) -> Loaded {
  load_modules(source("main.peak", text.as_bytes()), &mut Memory(files), std)
}

/// The value of the only let of the main script.
fn value(tree: &Tree) -> &Expr {
  let main = tree.scripts.len() - 2;
  for item in &tree.scripts[main].items {
    if let ItemKind::Statement(statement) = &item.kind
      && let StatementKind::Let(declaration) = &statement.kind
      && let Transfer::Value(value) = &declaration.value
    {
      return value;
    }
  }
  panic!("no let");
}

#[test]
fn imported_structs_start_literals() {
  let tree = load(
    "from \"./b.peak\" import { P as Q };\nlet q = Q { x: 1 };",
    &[("./a.peak", "export struct P { x: int }"), ("./b.peak", "export { P } from \"./a.peak\";")],
  );
  // The export is followed through the file that only passes it on.
  let tree = tree.expect("loads");
  assert!(matches!(value(&tree).kind, ExprKind::Struct { .. }));
  assert_eq!(tree.files, ["main.peak", "./b.peak", "./a.peak", "<std/prelude>"]);
  assert_eq!(tree.prelude, 3);
  let Export::Found(found) = find_export(&tree, 1, "P") else { panic!("not found") };
  assert_eq!(found.module, Module::File(0));
  assert!(matches!(find_export(&tree, 1, "x"), Export::Missing { hidden: false }));
}

#[test]
fn errors_name_their_file() {
  let error = load("from \"./a.peak\" import { a };", &[("./a.peak", "let = 1;")]).unwrap_err();
  assert_eq!(error.to_string(), "./a.peak:1:5: error[C101]: Expected an identifier, found '='");
  let error = load("from \"./a\" import { a };", &[("./a.peak", "")]).unwrap_err();
  assert_eq!(error.message, "Write the extension of the file: \"./a.peak\"");
  let error = load("from \"./a.peak\" import { a };", &[("./a.peak", "from \"./a.peak\" import { a };")]);
  assert_eq!(error.unwrap_err().code, "C309");
}

#[test]
fn the_source_must_be_utf_8() {
  let root = source("main.peak", b"let a = 1;\n \xff");
  let error = load_modules(root, &mut Memory(&[]), std).problems.remove(0);
  assert_eq!((error.code, error.span.line, error.span.column, error.span.offset), ("C111", 2, 2, 12));
  assert_eq!(error.path, "main.peak");
}

#[test]
fn derive_goes_before_its_type() {
  let text = "@derive(Show) enum E { A, B(int) } interface Show { fn show(this) -> int; }
    derive for Show { fn finish() -> int { return 1; } }";
  let tree = load(text, &[]).expect("loads");
  let items = &tree.scripts[0].items;
  assert!(matches!(&items[0].kind, ItemKind::Impl(written) if &*written.target.text == "E"));
  assert!(matches!(&items[1].kind, ItemKind::Function(written) if &*written.name.text == "show"));
  assert!(matches!(items[2].kind, ItemKind::Type(_)));
}

#[test]
fn texts_and_tuple_positions() {
  let tree = load("let a = `\n  x ${b.0.12}\n  y\n  `;", &[]).expect("loads");
  let ExprKind::Interpolation(parts) = &value(&tree).kind else { panic!("not parts") };
  assert!(matches!(&parts[0].kind, ExprKind::Text(text) if &**text == "x "));
  assert!(matches!(&parts[2].kind, ExprKind::Text(text) if &**text == "\ny"));
  assert_eq!((parts[1].start.line, parts[1].start.column), (2, 7));
  let ExprKind::Member { name, left, .. } = &parts[1].kind else { panic!("not a member") };
  assert_eq!(&*name.text, "012");
  assert!(matches!(&left.kind, ExprKind::Member { name, .. } if &*name.text == "000"));
}

#[test]
fn long_chains_are_dropped_without_recursion() {
  let text = format!("let a = 1{};", " + 1".repeat(200_000));
  assert!(load(&text, &[]).is_ok());
}
