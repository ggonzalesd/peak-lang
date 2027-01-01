//! What takes a value: a name, `(a, b)` or `{ name, age }`.

use peak_source::Result;

use super::Parser;
use crate::ast::{Binding, ExprKind, Let, Name, Parameter, Statement, StatementKind, Text, Transfer};
use crate::error;
use crate::lexer::{Lexer, Token, TokenKind};

impl Parser<'_> {
  pub(super) fn binding(&mut self) -> Result<Binding> {
    let start = self.current.span;
    if !self.at(TokenKind::OpenParen) && !self.at(TokenKind::OpenBrace) {
      return Ok(Binding::One(self.identifier()?));
    }
    self.enter_block()?;
    let binding = if self.take(TokenKind::OpenParen)? {
      let mut parts = vec![self.binding()?];
      while self.take(TokenKind::Comma)? {
        parts.push(self.binding()?);
      }
      self.expect(TokenKind::CloseParen)?;
      Binding::Tuple(start, parts)
    } else {
      self.advance()?;
      let mut parts = vec![self.field_binding()?];
      while self.take(TokenKind::Comma)? && !self.at(TokenKind::CloseBrace) {
        parts.push(self.field_binding()?);
      }
      self.expect(TokenKind::CloseBrace)?;
      Binding::Fields(start, parts)
    };
    self.block_depth -= 1;
    Ok(binding)
  }

  fn field_binding(&mut self) -> Result<(Name, Binding)> {
    let field = self.identifier()?;
    let part = if self.take(TokenKind::Colon)? { self.binding()? } else { Binding::One(field.clone()) };
    Ok((field, part))
  }

  /// The name of a parameter. If it takes its value apart, a `let` at the start
  /// of the body does it, and the name is how the code writes it.
  pub(super) fn parameter_name(&mut self, opened: &mut Vec<Statement>) -> Result<Name> {
    if !self.at(TokenKind::OpenParen) && !self.at(TokenKind::OpenBrace) {
      return self.identifier();
    }
    let mut value = self.node(ExprKind::Boolean(false));
    let binding = self.binding()?;
    let name = Name { text: Text::from(binding.to_string()), span: value.start, after: self.current.span };
    self.finish(&mut value);
    value.end = value.start.offset + value.start.length;
    value.kind = ExprKind::Name { name: name.clone(), ty: None };
    let declared = Let { binding, constant: false, exported: false, ty: None, value: Transfer::Value(value) };
    opened.push(Statement { start: name.span, kind: StatementKind::Let(declared) });
    Ok(name)
  }
}

/// The variables of `opened` would hide a parameter with the same name.
pub(super) fn check_opened(parameters: &[Parameter], opened: &[Statement]) -> Result<()> {
  let mut seen: Vec<&str> = parameters.iter().map(|parameter| &*parameter.name.text).collect();
  for statement in opened {
    let StatementKind::Let(declared) = &statement.kind else { continue };
    for name in declared.binding.names() {
      if &*name.text != "_" && seen.contains(&&*name.text) {
        return Err(error(name.span, "C206", format!("Duplicate variable '{}'", name.text)));
      }
      seen.push(&name.text);
    }
  }
  Ok(())
}

/// A method without a body has nothing to do with the fields.
pub(super) fn reject_opened(opened: &[Statement]) -> Result<()> {
  let Some(first) = opened.first() else { return Ok(()) };
  let message = "Without a body, a parameter has only a name";
  Err(error(first.start, "C101", message))
}

/// Skips `(a, b)` or `{ a, b: c }` from its second token, and the lexer goes
/// after it. False for other code.
pub fn skip_binding<'a>(second: Token<'a>, ahead: &mut Lexer<'a>) -> bool {
  let (mut depth, mut next) = (1usize, second);
  loop {
    match next.kind {
      TokenKind::OpenParen | TokenKind::OpenBrace => depth += 1,
      TokenKind::CloseParen | TokenKind::CloseBrace => depth -= 1,
      TokenKind::Identifier | TokenKind::Comma | TokenKind::Colon => {}
      _ => return false,
    }
    if depth == 0 {
      return true;
    }
    next = ahead.next_token();
  }
}
