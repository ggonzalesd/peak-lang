//! What a program uses from a library of C.

use std::rc::Rc;

use peak_source::{Result, Span};

use super::Parser;
use super::types::{member, unnamed};
use crate::ast::{
  Foreign, FunctionNode, Item, ItemKind, Member, Name, Parameter, Text, TypeItem, TypeKind, TypeNode,
};
use crate::error;
use crate::lexer::TokenKind;

/// The only field of a pointer.
const ADDRESS: &str = "address";

fn plain_type(name: Name) -> TypeNode {
  TypeNode { name, kind: TypeKind::Name { arguments: Vec::new() }, frozen: Vec::new() }
}

/// What a call gives: the result of C and then each `out`, alone or in a tuple.
fn whole_result(result: TypeNode, outs: Vec<Member>, returns: bool, span: Span) -> TypeNode {
  let mut values = outs;
  if returns {
    values.insert(0, member(unnamed(span), result.clone()));
  }
  if values.len() > 1 {
    return TypeNode { name: unnamed(span), kind: TypeKind::Tuple { values }, frozen: Vec::new() };
  }
  values.pop().and_then(|only| only.ty).unwrap_or(result)
}

impl Parser<'_> {
  /// `extern` can also be a name.
  pub(super) fn at_extern(&mut self) -> bool {
    self.word("extern") && (self.peek_kind() == TokenKind::Text || self.peek().is_word("struct"))
  }

  /// `extern struct Db;` or `extern "sqlite3" { ... }`.
  pub(super) fn external(&mut self, items: &mut Vec<Item>, start: Span, exported: bool) -> Result<()> {
    self.advance()?;
    if self.word("struct") {
      let kind = ItemKind::Type(self.pointer()?);
      items.push(Item { start, exported, kind });
      return Ok(());
    }
    let library = self.take_name()?;
    self.expect(TokenKind::OpenBrace)?;
    while !self.at(TokenKind::CloseBrace) {
      let start = self.current.span;
      if self.word("async") {
        let message = "An 'extern' function cannot be 'async' yet. It stops the event loop until it ends";
        return Err(self.fail("C351", message));
      }
      self.keyword("fn")?;
      let function = self.external_function(&library)?;
      items.push(Item { start, exported, kind: ItemKind::Function(Rc::new(function)) });
    }
    self.expect(TokenKind::CloseBrace)
  }

  fn pointer(&mut self) -> Result<TypeItem> {
    self.advance()?;
    let name = self.identifier()?;
    if !self.at(TokenKind::Semicolon) {
      let message = "An 'extern struct' is only a pointer, so it has no fields. Write ';' after its name";
      return Err(self.fail("C351", message));
    }
    self.advance()?;
    let named = |text: &str| Name { text: Text::from(text), ..name.clone() };
    let mut address = member(named(ADDRESS), plain_type(named("u64")));
    address.readonly = true;
    address.is_private = true;
    Ok(TypeItem {
      name,
      generics: Vec::new(),
      is_struct: true,
      is_record: false,
      is_extern: true,
      members: vec![address],
      derives: Vec::new(),
      notes: Vec::new(),
    })
  }

  fn external_function(&mut self, library: &Name) -> Result<FunctionNode> {
    let name = self.identifier()?;
    self.expect(TokenKind::OpenParen)?;
    let first = self.current.span;
    let (mut parameters, mut outs, mut order) = (Vec::new(), Vec::new(), Vec::new());
    while !self.at(TokenKind::CloseParen) {
      let name = self.identifier()?;
      self.expect(TokenKind::Colon)?;
      let is_out = self.word("out") && matches!(self.peek_kind(), TokenKind::Identifier);
      if is_out {
        self.advance()?;
      }
      let ty = self.annotation()?;
      order.push(is_out);
      if is_out {
        outs.push(member(unnamed(ty.name.span), ty));
      } else {
        parameters.push(Parameter { name, ty: Some(ty), converts: false, is_note: false, fallback: None });
      }
      if !self.take(TokenKind::Comma)? {
        break;
      }
    }
    self.expect(TokenKind::CloseParen)?;
    self.expect(TokenKind::Arrow)?;
    let result = self.annotation()?;
    let returns = &*result.name.text != "void";
    if self.at(TokenKind::Bang) {
      let message = "A function of C has no errors of Peak. Check what it returns in another function";
      return Err(self.fail("C351", message));
    }
    let symbol = self.symbol(&name)?;
    self.expect(TokenKind::Semicolon)?;
    let foreign =
      Foreign { library: library.clone(), file: library.text.clone(), symbol, outs: order, returns };
    Ok(FunctionNode {
      owner: None,
      is_static: false,
      is_private: false,
      is_native: true,
      is_async: false,
      is_parallel: false,
      is_generator: false,
      is_default: false,
      is_required: false,
      foreign: Some(foreign),
      first,
      generics: Vec::new(),
      parameters,
      yields: None,
      result: Some(whole_result(result, outs, returns, name.span)),
      converts_result: false,
      error: None,
      body: Vec::new(),
      after: self.current.span,
      name,
    })
  }

  /// The name in C, if it is another one: `= "curl_easy_setopt"`.
  fn symbol(&mut self, name: &Name) -> Result<Text> {
    if !self.take(TokenKind::Assign)? {
      return Ok(name.text.clone());
    }
    if !self.at(TokenKind::Text) {
      return Err(self.fail("C351", "Expected the name of the function in C, as in \"curl_easy_setopt\""));
    }
    let symbol = self.take_name()?;
    let valid = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    if symbol.text.is_empty() || !symbol.text.bytes().all(valid) {
      return Err(error(symbol.span, "C351", "This is not the name of a function of C"));
    }
    Ok(symbol.text)
  }
}
