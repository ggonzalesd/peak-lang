//! `decorator column(this: Field) -> Column { ... }` and its uses, as in
//! `@column id: int`. Its function starts with `@`, which a program cannot
//! write.

use std::rc::Rc;

use peak_source::{Result, Span};

use super::Parser;
use super::functions::Declaration;
use crate::ast::{FunctionNode, Item, ItemKind, Note, Text, TypeKind};
use crate::derive::decorator_name;
use crate::error;
use crate::lexer::TokenKind;

impl Parser<'_> {
  /// `decorator` can also be the name of something else.
  pub(super) fn at_decorator(&mut self) -> bool {
    self.word("decorator") && self.peek_kind() == TokenKind::Identifier
  }

  pub(super) fn decorator(&mut self, items: &mut Vec<Item>, start: Span, exported: bool) -> Result<()> {
    self.advance()?;
    let mut function = self.function(Declaration::default())?;
    check_decorator(&function)?;
    let name = function.name.clone();
    let repeated =
      |item: &Item| matches!(&item.kind, ItemKind::Decorator { name: other, .. } if other.text == name.text);
    if items.iter().any(repeated) {
      return Err(error(name.span, "C202", format!("Duplicate decorator '{}'", name.text)));
    }
    let place = function.parameters.first().and_then(|this| this.ty.clone());
    let place = place.ok_or_else(|| error(function.first, "C366", WHERE))?;
    function.name.text = decorator_name(&name.text);
    items.push(Item { start: name.span, exported, kind: ItemKind::Function(Rc::new(function)) });
    items.push(Item { start, exported, kind: ItemKind::Decorator { name, place } });
    Ok(())
  }

  /// `@column(primary: true)` or `@column`, after the `@`.
  pub(super) fn note(&mut self) -> Result<Note> {
    if !self.at(TokenKind::Identifier) {
      return Err(self.fail("C101", "Expected the name of a decorator after '@'"));
    }
    let name = self.take_name()?;
    let (arguments, close) = match self.at(TokenKind::OpenParen) {
      true => self.arguments()?,
      false => (Vec::new(), name.span),
    };
    Ok(Note { name, arguments, close, after: self.current.span })
  }
}

pub(crate) const WHERE: &str = "The first parameter says where the decorator goes: 'this: Field', 'this: Type' or 'this: Variant', of \
   \"std/derive\"";

fn check_decorator(function: &FunctionNode) -> Result<()> {
  let name = &function.name;
  if matches!(&*name.text, "derive" | "name") {
    return Err(error(name.span, "C366", format!("'@{}' belongs to the language", name.text)));
  }
  if let Some(generic) = function.generics.first() {
    return Err(error(generic.name.span, "C366", "A decorator has no type parameters"));
  }
  let this = function.parameters.first();
  let place = this.filter(|this| &*this.name.text == "this" && this.fallback.is_none() && !this.converts);
  let place = place.and_then(|this| this.ty.as_ref());
  let plain = |kind: &TypeKind| matches!(kind, TypeKind::Name { arguments } if arguments.is_empty());
  if !place.is_some_and(|place| plain(&place.kind) && place.frozen.is_empty()) {
    return Err(error(function.first, "C366", WHERE));
  }
  if let Some(failure) = &function.error {
    return Err(error(
      failure.name.span,
      "C366",
      "A decorator runs when the program starts, so it cannot fail",
    ));
  }
  if function.result.as_ref().is_none_or(|result| result.name.text == Text::from("void")) {
    return Err(error(name.span, "C366", "A decorator gives the value that a 'derive for' reads"));
  }
  Ok(())
}
