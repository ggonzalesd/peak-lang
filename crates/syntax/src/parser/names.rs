//! Looks ahead to tell what a name starts.

use super::Parser;
use super::bindings::skip_binding;
use crate::lexer::{Lexer, TokenKind, closes_types};

impl Parser<'_> {
  pub(super) fn generic_name(&self) -> bool {
    self.word("Option") || self.word("Result")
  }

  pub(super) fn struct_name(&self) -> bool {
    self.word("Self")
      || (self.current.kind == TokenKind::Identifier && self.structs.contains(self.current.text))
  }

  /// `struct { ... }` or `record { ... }`. A variable can also be called
  /// `record`, as in `match record { ... }`.
  pub(super) fn at_shape(&mut self) -> bool {
    let record = self.word("record");
    if !(record || self.word("struct")) || self.peek_kind() != TokenKind::OpenBrace {
      return false;
    }
    let mut ahead = self.lexer;
    let first = ahead.next_token().kind;
    !record
      || matches!(first, TokenKind::CloseBrace | TokenKind::Spread)
      || (first == TokenKind::Identifier
        && matches!(ahead.next_token().kind, TokenKind::Colon | TokenKind::Comma | TokenKind::CloseBrace))
  }

  /// True if type arguments start at the lookahead and go before one of the
  /// given tokens. Otherwise the `<` is a comparison.
  pub(super) fn generic_before(&mut self, kinds: &[TokenKind]) -> bool {
    if self.peek_kind() != TokenKind::Less {
      return false;
    }
    closes_types(self.lexer, |name| self.spaces.contains(name)).is_some_and(|next| kinds.contains(&next.kind))
  }

  /// Finds `name =>`, `(...) =>` and `(...) ->`, maybe after `async`.
  pub(super) fn at_lambda(&mut self) -> bool {
    let mut next = self.peek();
    let mut ahead = self.lexer;
    let mut first = self.current.kind;
    if self.word("async") && matches!(next.kind, TokenKind::Identifier | TokenKind::OpenParen) {
      first = next.kind;
      next = ahead.next_token();
    }
    if first == TokenKind::Identifier {
      return next.kind == TokenKind::FatArrow;
    }
    if first != TokenKind::OpenParen {
      return false;
    }
    let mut depth = 1usize;
    loop {
      match next.kind {
        _ if next.error.is_some() => return false,
        TokenKind::Eof | TokenKind::Semicolon => return false,
        TokenKind::OpenParen => depth += 1,
        TokenKind::CloseParen => depth -= 1,
        _ => {}
      }
      if depth == 0 {
        break;
      }
      next = ahead.next_token();
    }
    matches!(ahead.next_token().kind, TokenKind::FatArrow | TokenKind::Arrow)
  }

  /// Finds `name in`, `(name, name) in` and `{ name } in`. Other loops have a condition.
  pub(super) fn at_each(&mut self) -> bool {
    if self.at(TokenKind::Identifier) {
      let mut ahead = self.lexer;
      return at_in(&mut ahead);
    }
    if !self.at(TokenKind::OpenParen) && !self.at(TokenKind::OpenBrace) {
      return false;
    }
    let next = self.peek();
    let mut ahead = self.lexer;
    skip_binding(next, &mut ahead) && at_in(&mut ahead)
  }

  /// `test` and `describe` are normal names unless a text follows, perhaps
  /// after a modifier and its arguments.
  pub(super) fn at_test(&mut self) -> bool {
    if !self.word("test") && !self.word("describe") {
      return false;
    }
    match self.peek_kind() {
      TokenKind::Text => return true,
      TokenKind::Dot => {}
      _ => return false,
    }
    let mut ahead = self.lexer;
    let mut kind = TokenKind::Dot;
    while kind == TokenKind::Dot {
      if ahead.next_token().kind != TokenKind::Identifier {
        return false;
      }
      let mut next = ahead.next_token();
      let mut depth = 0isize;
      while next.kind == TokenKind::OpenParen || depth != 0 {
        if next.error.is_some() || next.kind == TokenKind::Eof {
          return false;
        }
        depth += isize::from(next.kind == TokenKind::OpenParen);
        depth -= isize::from(next.kind == TokenKind::CloseParen);
        next = ahead.next_token();
        if depth == 0 {
          break;
        }
      }
      kind = next.kind;
    }
    kind == TokenKind::Text
  }

  /// `assert.stops("message") { }` and `assert.prints("text") { }`.
  pub(super) fn at_block_assert(&mut self) -> bool {
    if !self.word("assert") || self.peek_kind() != TokenKind::Dot {
      return false;
    }
    let mut ahead = self.lexer;
    if ahead.next_token().kind != TokenKind::Identifier || ahead.next_token().kind != TokenKind::OpenParen {
      return false;
    }
    let mut depth = 1usize;
    while depth > 0 {
      let next = ahead.next_token();
      match next.kind {
        _ if next.error.is_some() => return false,
        TokenKind::Eof => return false,
        TokenKind::OpenParen => depth += 1,
        TokenKind::CloseParen => depth -= 1,
        _ => {}
      }
    }
    ahead.next_token().kind == TokenKind::OpenBrace
  }
}

/// Whether the `in` of a `for` comes now, perhaps after `.await`, `?` or `!`.
fn at_in(ahead: &mut Lexer<'_>) -> bool {
  let mut token = ahead.next_token();
  if token.kind == TokenKind::Dot {
    if !ahead.next_token().is_word("await") {
      return false;
    }
    token = ahead.next_token();
  }
  if matches!(token.kind, TokenKind::Question | TokenKind::Bang) {
    token = ahead.next_token();
  }
  token.is_word("in")
}
