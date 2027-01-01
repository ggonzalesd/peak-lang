//! The declarations of a file, for its outline.

use peak_source::Span;
use peak_syntax::ast::{
  Binding, FunctionNode, Item, ItemKind, Member, Name, Statement, StatementKind, TestKind,
};
use peak_syntax::lexer::{Lexer, TokenKind};
use serde_json::{Value, json};

use crate::index::Index;
use crate::position::Lines;
use crate::protocol::Range;

// The numbers of the protocol.
const METHOD: u8 = 6;
const FIELD: u8 = 8;
const ENUM: u8 = 10;
const INTERFACE: u8 = 11;
const FUNCTION: u8 = 12;
const VARIABLE: u8 = 13;
const CONSTANT: u8 = 14;
const VARIANT: u8 = 22;
const STRUCT: u8 = 23;
const TEST: u8 = 24;

pub(crate) fn symbols(index: &Index, lines: &Lines<'_>) -> Vec<Value> {
  let items = index.script().map_or(&[][..], |script| &script.items);
  let writer = Writer { text: &index.text, lines };
  let mut symbols = Vec::new();
  for (at, item) in items.iter().enumerate() {
    let end = items.get(at + 1).map_or(index.text.len(), |next| next.start.offset as usize);
    writer.item(item, end, &mut symbols);
  }
  symbols
}

struct Writer<'a> {
  text: &'a str,
  lines: &'a Lines<'a>,
}

impl Writer<'_> {
  /// From the start of a declaration to its last line. What comes next can
  /// have a comment, which is not part of this one.
  fn range(&self, start: Span, name: Span, end: usize) -> Range {
    let start = start.offset.min(name.offset) as usize;
    let least = (name.offset + name.length) as usize;
    let code = self.text.get(least..end.max(least)).unwrap_or_default();
    let (mut lexer, mut length) = (Lexer::new(code, 0), 0);
    loop {
      let token = lexer.next_or_skip();
      if token.kind == TokenKind::Eof {
        break;
      }
      length = (token.span.offset + token.span.length) as usize;
    }
    Range { start: self.lines.position(start), end: self.lines.position(least + length) }
  }

  fn symbol(
    &self,
    text: &str,
    kind: u8,
    (start, name, end): (Span, Span, usize),
    inside: Vec<Value>,
  ) -> Value {
    let from = name.offset as usize;
    let own =
      Range { start: self.lines.position(from), end: self.lines.position(from + name.length as usize) };
    // The protocol does not take an empty name.
    let text = if text.is_empty() { "?" } else { text };
    let range = self.range(start, name, end);
    json!({ "name": text, "kind": kind, "range": range, "selectionRange": own, "children": inside })
  }

  fn members(&self, members: &[Member], kind: u8) -> Vec<Value> {
    members.iter().map(|member| self.leaf(&member.name, kind)).collect()
  }

  fn leaf(&self, name: &Name, kind: u8) -> Value {
    self.symbol(&name.text, kind, (name.span, name.span, 0), Vec::new())
  }

  fn item(&self, item: &Item, end: usize, symbols: &mut Vec<Value>) {
    let named =
      |name: &Name, kind, inside| self.symbol(&name.text, kind, (item.start, name.span, end), inside);
    match &item.kind {
      ItemKind::Type(source) if source.is_struct => {
        symbols.push(named(&source.name, STRUCT, self.members(&source.members, FIELD)));
      }
      ItemKind::Type(source) => {
        symbols.push(named(&source.name, ENUM, self.members(&source.members, VARIANT)));
      }
      ItemKind::Alias { name, .. } => symbols.push(named(name, STRUCT, Vec::new())),
      ItemKind::Interface { name, methods, .. } => {
        let methods = methods.iter().map(|method| self.leaf(&method.name, METHOD)).collect();
        symbols.push(named(name, INTERFACE, methods));
      }
      ItemKind::Function(function) => symbols.extend(self.function(function, item.start, end)),
      ItemKind::Statement(statement) => self.statement(statement, end, symbols),
      ItemKind::Macro { name, .. } | ItemKind::Decorator { name, .. } => {
        symbols.push(named(name, FUNCTION, Vec::new()))
      }
      ItemKind::Import(_) | ItemKind::Impl(_) | ItemKind::Derive { .. } => {}
    }
  }

  /// A method has the name of its type, to find it in a long list.
  fn function(&self, function: &FunctionNode, start: Span, end: usize) -> Option<Value> {
    let name = &function.name;
    // The compiler writes the methods of @derive.
    let from = name.span.offset as usize;
    if self.text.get(from..from + name.span.length as usize) != Some(&name.text) {
      return None;
    }
    let (text, kind) = match &function.owner {
      Some(owner) => (format!("{}.{}", owner.text, name.text), METHOD),
      None => (name.text.to_string(), FUNCTION),
    };
    Some(self.symbol(&text, kind, (start, name.span, end), Vec::new()))
  }

  fn statement(&self, statement: &Statement, end: usize, symbols: &mut Vec<Value>) {
    match &statement.kind {
      StatementKind::Let(declared) => {
        let kind = if declared.constant { CONSTANT } else { VARIABLE };
        let names = match &declared.binding {
          Binding::One(name) => std::slice::from_ref(name),
          Binding::Tuple(names) => names,
        };
        for name in names.iter().filter(|name| &*name.text != "_") {
          symbols.push(self.symbol(&name.text, kind, (statement.start, name.span, end), Vec::new()));
        }
      }
      StatementKind::Test(test) => {
        let mut inside = Vec::new();
        if test.kind == TestKind::Group {
          for (at, found) in test.body.iter().enumerate() {
            let next = test.body.get(at + 1).map_or(end, |next| next.start.offset as usize);
            if matches!(found.kind, StatementKind::Test(_)) {
              self.statement(found, next, &mut inside);
            }
          }
        }
        symbols.push(self.symbol(&test.name, TEST, (statement.start, test.title.start, end), inside));
      }
      _ => {}
    }
  }
}
