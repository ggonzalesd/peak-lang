//! `match` and the patterns of its arms and of `if let`.

use std::rc::Rc;

use peak_source::{Result, Span};

use super::Parser;
use crate::ast::{Arm, Expr, ExprKind, Name, PartPattern, Pattern, PatternKind, ValuePattern};
use crate::error;
use crate::lexer::TokenKind;

impl Parser<'_> {
  fn at_value(&self) -> bool {
    use TokenKind as K;
    matches!(
      self.current.kind,
      K::Integer(_) | K::Float(_) | K::Minus | K::Character(_) | K::Text | K::LongText
    ) || self.word("true")
      || self.word("false")
  }

  fn pattern_value(&mut self) -> Result<Expr> {
    if !self.at_value() {
      return Err(self.fail("C246", "Expected a value such as 3, 'a' or \"text\""));
    }
    let start = self.current.span;
    let value = if self.at(TokenKind::Minus) { self.unary()? } else { self.primary()? };
    if matches!(value.kind, ExprKind::Interpolation(_) | ExprKind::Unary { .. }) {
      return Err(error(start, "C246", "The value of an arm cannot need a calculation"));
    }
    Ok(value)
  }

  fn choice(&mut self) -> Result<ValuePattern> {
    let first = self.pattern_value()?;
    let mut last = None;
    let inclusive = self.at(TokenKind::RangeInclusive);
    if inclusive || self.at(TokenKind::Range) {
      self.advance()?;
      last = Some(self.pattern_value()?);
    }
    Ok(ValuePattern { first, last, inclusive })
  }

  /// `3 | 5..8`.
  fn choices(&mut self) -> Result<Vec<ValuePattern>> {
    let mut choices = Vec::new();
    loop {
      choices.push(self.choice()?);
      if !self.take(TokenKind::Pipe)? {
        return Ok(choices);
      }
    }
  }

  /// `("GET", path)`.
  fn tuple_pattern(&mut self) -> Result<Pattern> {
    let start = self.current.span;
    self.expect(TokenKind::OpenParen)?;
    let mut parts = Vec::new();
    while !self.at(TokenKind::CloseParen) {
      if self.at_value() {
        parts.push(PartPattern::Values(self.choices()?));
      } else if self.at(TokenKind::Identifier) && self.peek_kind() != TokenKind::Dot {
        parts.push(PartPattern::Name(self.take_name()?));
      } else {
        return Err(self.fail("C246", "Inside a tuple, expected a value such as 3, a new name or _"));
      }
      if !self.take(TokenKind::Comma)? {
        break;
      }
    }
    self.expect(TokenKind::CloseParen)?;
    Ok(Pattern { start, kind: PatternKind::Tuple(parts) })
  }

  /// The names between parentheses that receive the values of a variant.
  fn bindings(&mut self) -> Result<(Span, Vec<Name>)> {
    let open = self.current.span;
    let mut bindings = Vec::new();
    if self.take(TokenKind::OpenParen)? {
      loop {
        bindings.push(self.identifier()?);
        if !self.take(TokenKind::Comma)? {
          break;
        }
      }
      self.expect(TokenKind::CloseParen)?;
    }
    Ok((open, bindings))
  }

  /// `.Some(value)` or `Color.Red` in an arm.
  fn arm_variant(&mut self) -> Result<Pattern> {
    let start = self.current.span;
    let mut qualifier = None;
    if !self.at(TokenKind::Dot) {
      if !self.at(TokenKind::Identifier) || self.peek_kind() != TokenKind::Dot {
        return Err(self.fail("C246", "Expected a variant such as .Name, a value such as 3 or _"));
      }
      qualifier = Some(self.take_name()?);
    }
    self.expect(TokenKind::Dot)?;
    let variant = self.identifier()?;
    let (open, bindings) = self.bindings()?;
    Ok(Pattern { start, kind: PatternKind::Variant { qualifier, variant, bindings, open } })
  }

  /// The pattern of `if let`, with its `=`. The dot is optional.
  pub(super) fn let_pattern(&mut self) -> Result<Pattern> {
    let start = self.current.span;
    if !self.at(TokenKind::Identifier) {
      return Err(self.fail("C215", "Expected an enum variant"));
    }
    let mut variant = self.take_name()?;
    let mut qualifier = None;
    if self.take(TokenKind::Dot)? {
      qualifier = Some(variant);
      variant = self.identifier()?;
    }
    let (open, bindings) = self.bindings()?;
    self.expect(TokenKind::Assign)?;
    Ok(Pattern { start, kind: PatternKind::Variant { qualifier, variant, bindings, open } })
  }

  pub(super) fn match_expression(&mut self) -> Result<Expr> {
    let mut result = self.node(ExprKind::Boolean(false));
    self.advance()?;
    let value = Box::new(self.expression(0)?);
    self.expect(TokenKind::OpenBrace)?;
    self.enter_block()?;
    let mut arms: Vec<Arm> = Vec::new();
    while !self.at(TokenKind::CloseBrace) {
      if arms.last().is_some_and(|arm| matches!(arm.pattern.kind, PatternKind::Rest)) {
        return Err(self.fail("C247", "The arm '_' goes last"));
      }
      self.arm(&mut arms)?;
      if !self.take(TokenKind::Comma)? {
        break;
      }
    }
    result.close = self.current.span;
    self.expect(TokenKind::CloseBrace)?;
    self.block_depth -= 1;
    result.kind = ExprKind::Match { value, arms };
    Ok(result)
  }

  /// Reads one arm. Each variant of it gets its own, with the same body.
  fn arm(&mut self, arms: &mut Vec<Arm>) -> Result<()> {
    let start = self.current.span;
    let mut patterns = Vec::new();
    if self.word("_") && self.peek_kind() == TokenKind::FatArrow {
      patterns.push(Pattern { start, kind: PatternKind::Rest });
      self.advance()?;
      self.advance()?;
    } else {
      if self.at_value() {
        patterns.push(Pattern { start, kind: PatternKind::Values(self.choices()?) });
      } else {
        loop {
          let tuple = self.at(TokenKind::OpenParen);
          patterns.push(if tuple { self.tuple_pattern()? } else { self.arm_variant()? });
          if !self.take(TokenKind::Pipe)? {
            break;
          }
        }
      }
      if !self.take(TokenKind::FatArrow)? {
        return Err(self.fail("C110", "Expected '=>'"));
      }
    }
    let body = Rc::new(self.value_body()?);
    arms.extend(patterns.into_iter().map(|pattern| Arm { pattern, body: Rc::clone(&body) }));
    Ok(())
  }
}
