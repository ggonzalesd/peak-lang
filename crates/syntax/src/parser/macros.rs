//! Macros: who declares one gives the functions, and `#name` calls them for
//! what is written after it. The names of those functions start with `#`, which
//! a program cannot write.

use std::collections::HashSet;
use std::rc::Rc;

use peak_source::{Diagnostic, Result, Span};

use super::Parser;
use super::expressions::POSTFIX_ONLY;
use super::functions::Declaration;
use crate::ast::{Expr, ExprKind, FunctionNode, Item, ItemKind, Name, Text};
use crate::error;
use crate::lexer::TokenKind;
use crate::modules::declares;

/// The functions of a macro that reads data.
const DATA: [&str; 4] = ["null", "value", "list", "object"];

/// The name that a program cannot write, such as `#json.list`.
pub(crate) fn part_name(name: &str, part: &str) -> Text {
  format!("#{name}.{part}").into()
}

/// An import has to know which of the two it takes.
pub(super) fn reject_shared_names(items: &[Item], errors: &mut Vec<Diagnostic>) {
  let exported = || items.iter().filter(|item| item.exported);
  for item in exported() {
    let same = |other: &Item| std::mem::discriminant(&other.kind) == std::mem::discriminant(&item.kind);
    if let ItemKind::Macro { name, .. } | ItemKind::Decorator { name, .. } = &item.kind
      && exported().any(|other| !same(other) && declares(other, &name.text))
    {
      errors.push(*error(name.span, "C202", format!("Duplicate export '{}'", name.text)));
    }
  }
}

impl Parser<'_> {
  pub(super) fn at_macro(&mut self) -> bool {
    self.word("macro") && self.peek_kind() == TokenKind::Identifier
  }

  /// `macro json: data { ... }`. Its functions are items too.
  pub(super) fn macro_definition(
    &mut self,
    items: &mut Vec<Item>,
    start: Span,
    exported: bool,
  ) -> Result<()> {
    self.advance()?;
    let name = self.identifier()?;
    if items
      .iter()
      .any(|item| matches!(&item.kind, ItemKind::Macro { name: other, .. } if other.text == name.text))
    {
      return Err(error(name.span, "C202", format!("Duplicate macro '{}'", name.text)));
    }
    self.expect(TokenKind::Colon)?;
    if !self.word("data") {
      return Err(self.missing("C363", "Expected 'data', which is what a macro can read"));
    }
    self.advance()?;
    self.expect(TokenKind::OpenBrace)?;
    let errors = self.errors.len();
    let mut functions: Vec<FunctionNode> = Vec::new();
    while !self.take(TokenKind::CloseBrace)? {
      let start = self.mark();
      match self.macro_function(&functions) {
        Ok(function) => functions.push(function),
        Err(problem) => self.recover(start, problem)?,
      }
    }
    let lacks = DATA.iter().find(|part| functions.iter().all(|function| *function.name.text != ***part));
    if let Some(part) = lacks.filter(|_| errors == self.errors.len()) {
      return Err(error(name.span, "C363", format!("The macro '{}' needs the function '{part}'", name.text)));
    }
    let parts = functions.iter().map(|function| function.name.text.clone()).collect();
    for mut function in functions {
      function.name.text = part_name(&name.text, &function.name.text);
      let start = function.name.span;
      items.push(Item { start, exported, kind: ItemKind::Function(Rc::new(function)) });
    }
    items.push(Item { start, exported, kind: ItemKind::Macro { name, parts } });
    Ok(())
  }

  fn macro_function(&mut self, others: &[FunctionNode]) -> Result<FunctionNode> {
    self.keyword("fn")?;
    if !DATA.contains(&self.current.text) {
      let message = format!("A macro that reads data has the functions {}", DATA.join(", "));
      return Err(self.fail("C363", message));
    }
    if others.iter().any(|other| *other.name.text == *self.current.text) {
      return Err(self.fail("C363", format!("Repeated function '{}'", self.current.text)));
    }
    self.function(Declaration::default())
  }

  /// `#json { ... }`, and any other data after the name.
  pub(super) fn macro_call(&mut self) -> Result<Expr> {
    let start = self.current.span;
    self.advance()?;
    if !self.at(TokenKind::Identifier) || self.current.span.offset != start.offset + 1 {
      return Err(self.fail("C101", "Expected the name of a macro next to '#'. A comment starts with '//'"));
    }
    let name = self.take_name()?;
    let mut result = self.data(&name, false)?;
    result.start = start;
    if let ExprKind::Call { left, .. } = &mut result.kind
      && let ExprKind::Name { name: called, .. } = &mut left.kind
    {
      called.span = name.span;
    }
    Ok(result)
  }

  /// A call of a function of the macro. Its name has no length, because the
  /// program does not have it.
  fn part_call(&self, name: &Name, part: &str, arguments: Vec<Expr>, mut node: Expr) -> Expr {
    let span = Span { length: 0, ..node.start };
    let called = Name { text: part_name(&name.text, part), span, after: node.start };
    let kind = ExprKind::Name { name: called, ty: None };
    let left = Box::new(Expr {
      start: node.start,
      mark: node.start,
      after: node.start,
      close: node.start,
      end: 0,
      kind,
    });
    node.kind = ExprKind::Call { left, arguments };
    self.finish(&mut node);
    node
  }

  /// Inside an object or a list, `inside` takes any expression. Outside, an
  /// operator goes after the whole macro.
  fn data(&mut self, name: &Name, inside: bool) -> Result<Expr> {
    let mut node = self.node(ExprKind::Boolean(false));
    let (part, argument) = match self.current.kind {
      TokenKind::OpenBrace => ("object", self.nested(|parser| parser.data_fields(name))?),
      TokenKind::OpenBracket => ("list", self.nested(|parser| parser.data_items(name))?),
      TokenKind::Identifier if self.word("null") => {
        node.close = node.start;
        self.advance()?;
        let result = self.part_call(name, "null", Vec::new(), node);
        self.end_data(name, inside, "null")?;
        return Ok(result);
      }
      _ => {
        let value = self.expression(if inside { 0 } else { POSTFIX_ONLY })?;
        node.close = value.close;
        return Ok(self.part_call(name, "value", vec![value], node));
      }
    };
    node.close = argument.close;
    let result = self.part_call(name, part, vec![argument], node);
    self.end_data(name, inside, if part == "list" { "a list" } else { "an object" })?;
    Ok(result)
  }

  fn nested(&mut self, read: impl FnOnce(&mut Self) -> Result<Expr>) -> Result<Expr> {
    self.enter_block()?;
    let result = read(self)?;
    self.block_depth -= 1;
    Ok(result)
  }

  /// `[1, 2].length` inside a macro is not a list of the language.
  fn end_data(&self, name: &Name, inside: bool, what: &str) -> Result<()> {
    let ends =
      matches!(self.current.kind, TokenKind::Comma | TokenKind::CloseBrace | TokenKind::CloseBracket);
    if !inside || ends || self.at(TokenKind::Eof) {
      return Ok(());
    }
    let message =
      format!("This is {what} of #{}. To use it as a value of Peak, write it between parentheses", name.text);
    Err(self.fail("C364", message))
  }

  /// `[a, b]` as a list of data.
  fn data_items(&mut self, name: &Name) -> Result<Expr> {
    let mut list = self.node(ExprKind::Boolean(false));
    self.advance()?;
    let mut items = Vec::new();
    while !self.at(TokenKind::CloseBracket) {
      items.push(self.data(name, true)?);
      if !self.take(TokenKind::Comma)? {
        break;
      }
    }
    list.close = self.current.span;
    self.expect(TokenKind::CloseBracket)?;
    list.kind = ExprKind::List(items);
    self.finish(&mut list);
    Ok(list)
  }

  /// `{ a, b: 1 }` as a list of names and data.
  fn data_fields(&mut self, name: &Name) -> Result<Expr> {
    let mut object = self.node(ExprKind::Boolean(false));
    self.advance()?;
    let mut fields = Vec::new();
    let mut known = HashSet::new();
    while !self.at(TokenKind::CloseBrace) {
      let mut field = self.node(ExprKind::Boolean(false));
      let (key, short) = self.data_key()?;
      if let ExprKind::Text(text) = &key.kind
        && !known.insert(text.clone())
      {
        return Err(error(key.start, "C364", format!("Repeated key '{text}'")));
      }
      let value = match short {
        Some(variable) if !self.at(TokenKind::Colon) => {
          if !matches!(self.current.kind, TokenKind::Comma | TokenKind::CloseBrace) {
            return Err(self.missing("C100", "Expected ':'"));
          }
          let node = Expr { kind: ExprKind::Boolean(false), ..key.clone() };
          self.part_call(name, "value", vec![variable], node)
        }
        _ => {
          self.expect(TokenKind::Colon)?;
          self.data(name, true)?
        }
      };
      field.close = value.close;
      self.finish(&mut field);
      field.kind = ExprKind::Tuple(vec![key, value]);
      fields.push(field);
      if !self.take(TokenKind::Comma)? {
        break;
      }
    }
    object.close = self.current.span;
    self.expect(TokenKind::CloseBrace)?;
    object.kind = ExprKind::List(fields);
    self.finish(&mut object);
    Ok(object)
  }

  /// A name, a text or `[value]`. A name also gives the variable that it has if
  /// no value follows.
  fn data_key(&mut self) -> Result<(Expr, Option<Expr>)> {
    let mut key = self.node(ExprKind::Boolean(false));
    match self.current.kind {
      TokenKind::Text => key.kind = self.string_literal()?.kind.clone(),
      TokenKind::OpenBracket => {
        self.advance()?;
        // A number is also a key, as in JavaScript.
        let value = self.expression(0)?;
        self.expect(TokenKind::CloseBracket)?;
        (key.start, key.mark) = (value.start, value.mark);
        key.kind = ExprKind::Interpolation(vec![value]);
      }
      TokenKind::Identifier => {
        let name = self.identifier()?;
        let mut variable = key.clone();
        key.kind = ExprKind::Text(name.text.clone());
        self.finish(&mut key);
        self.finish(&mut variable);
        variable.kind = ExprKind::Name { name, ty: None };
        return Ok((key, Some(variable)));
      }
      TokenKind::Spread => return Err(self.fail("C364", "A macro has no '...'. Write each key")),
      _ => return Err(self.missing("C364", "Expected a key: a name, a text or [value]")),
    }
    self.finish(&mut key);
    Ok((key, None))
  }
}
