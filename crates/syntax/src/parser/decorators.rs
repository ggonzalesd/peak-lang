//! `decorator column(this: Field) -> Column { ... }` and its uses, as in
//! `@column id: int`. Its function starts with `@`, which a program cannot
//! write.

use std::rc::Rc;

use peak_source::{Result, Span};

use super::Parser;
use super::functions::Declaration;
use crate::ast::{FunctionNode, Item, ItemKind, Note, Text, TypeKind, TypeNode};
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
    let typed = take_place_type(&mut function)?;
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
    items.push(Item { start, exported, kind: ItemKind::Decorator { name, place, typed } });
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

/// Takes the `<T>` of `this: Field<T>`, because the value of the place is the
/// same for every type.
fn take_place_type(function: &mut FunctionNode) -> Result<bool> {
  let Some(place) = function.parameters.first_mut().and_then(|this| this.ty.as_mut()) else {
    return Ok(false);
  };
  let TypeKind::Name { arguments } = &mut place.kind else { return Ok(false) };
  if arguments.is_empty() {
    return Ok(false);
  }
  let plain = |node: &TypeNode| matches!(&node.kind, TypeKind::Name { arguments } if arguments.is_empty());
  let (here, name) = (place.name.span, &place.name.text);
  let known = match (&arguments[..], &function.generics[..]) {
    ([wanted], [generic]) => plain(wanted) && wanted.name.text == generic.name.text,
    _ => false,
  };
  if !known || &**name == "Variant" {
    let message = match &**name {
      "Variant" => "A variant has no type. Write 'this: Variant'".to_owned(),
      _ => format!(
        "'this: {name}<T>' gives its type to the only type parameter: decorator name<T>(this: {name}<T>)"
      ),
    };
    return Err(error(here, "C366", message));
  }
  arguments.clear();
  Ok(true)
}

fn check_decorator(function: &FunctionNode) -> Result<()> {
  let name = &function.name;
  if matches!(&*name.text, "derive" | "name") {
    return Err(error(name.span, "C366", format!("'@{}' belongs to the language", name.text)));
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
