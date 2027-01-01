//! `match` and the patterns of its arms and of `if let`.

use std::rc::Rc;

use peak_source::{Result, Span};

use super::Parser;
use crate::ast::{Arm, Expr, ExprKind, Name, PartPattern, Pattern, PatternKind, ValuePattern};
use crate::error;
use crate::lexer::TokenKind;

/// How many patterns the `|` inside one can give.
const MAX_WAYS: usize = 64;

/// A pattern for each list of what the variant has inside.
fn variants(
  start: Span,
  qualifier: Option<&Name>,
  variant: &Name,
  open: Span,
  lists: Vec<Vec<PartPattern>>,
) -> Vec<Pattern> {
  let pattern = |bindings| {
    let (qualifier, variant) = (qualifier.cloned(), variant.clone());
    Pattern { start, kind: PatternKind::Variant { qualifier, variant, bindings, open } }
  };
  lists.into_iter().map(pattern).collect()
}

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
      return Err(self.missing("C246", "Expected a value such as 3, 'a' or \"text\""));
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

  /// The ways to fill one place inside a pattern, which are several with `|`.
  fn part(&mut self) -> Result<Vec<PartPattern>> {
    if self.at_value() {
      return Ok(vec![PartPattern::Values(self.choices()?)]);
    }
    let name = self.at(TokenKind::Identifier) && self.peek_kind() != TokenKind::Dot;
    if name && (self.peek_kind() == TokenKind::OpenParen || self.word("None")) {
      return Err(self.fail("C246", "Inside a pattern, a variant starts with a dot, as in .Some(value)"));
    }
    if name {
      return Ok(vec![PartPattern::Name(self.identifier()?)]);
    }
    if !matches!(self.current.kind, TokenKind::Identifier | TokenKind::Dot | TokenKind::OpenParen) {
      let message = "Inside a pattern, expected a value such as 3, a variant such as .Name, a new name or _";
      return Err(self.fail("C246", message));
    }
    self.enter_block()?;
    let patterns = self.alternatives()?;
    self.block_depth -= 1;
    Ok(patterns.into_iter().map(|pattern| PartPattern::Nested(Box::new(pattern))).collect())
  }

  /// Variants and tuples joined with `|`.
  fn alternatives(&mut self) -> Result<Vec<Pattern>> {
    let mut patterns = Vec::new();
    loop {
      let tuple = self.at(TokenKind::OpenParen);
      patterns.extend(if tuple { self.tuple_pattern()? } else { self.arm_variant()? });
      if !self.take(TokenKind::Pipe)? {
        return Ok(patterns);
      }
    }
  }

  /// The places between parentheses. A `|` inside one gives a list for each
  /// of its ways.
  fn parts(&mut self) -> Result<Vec<Vec<PartPattern>>> {
    let start = self.current.span;
    self.expect(TokenKind::OpenParen)?;
    let mut lists = vec![Vec::new()];
    while !self.at(TokenKind::CloseParen) {
      let ways = self.part()?;
      if lists.len() * ways.len() > MAX_WAYS {
        return Err(error(start, "C246", "This pattern joins too many variants with '|'"));
      }
      lists = lists
        .iter()
        .flat_map(|list| ways.iter().map(move |way| [list.as_slice(), std::slice::from_ref(way)].concat()))
        .collect();
      if !self.take(TokenKind::Comma)? {
        break;
      }
    }
    self.expect(TokenKind::CloseParen)?;
    Ok(lists)
  }

  /// `("GET", path)`.
  fn tuple_pattern(&mut self) -> Result<Vec<Pattern>> {
    let start = self.current.span;
    let lists = self.parts()?;
    Ok(lists.into_iter().map(|parts| Pattern { start, kind: PatternKind::Tuple(parts) }).collect())
  }

  /// What a variant has between its parentheses, if it has them.
  fn bindings(&mut self) -> Result<(Span, Vec<Vec<PartPattern>>)> {
    let open = self.current.span;
    if !self.at(TokenKind::OpenParen) {
      return Ok((open, vec![Vec::new()]));
    }
    if self.peek_kind() == TokenKind::CloseParen {
      self.advance()?;
      return Err(self.missing("C100", "Expected an identifier"));
    }
    Ok((open, self.parts()?))
  }

  /// `.Some(value)` or `Color.Red` in an arm.
  fn arm_variant(&mut self) -> Result<Vec<Pattern>> {
    let start = self.current.span;
    let mut qualifier = None;
    if !self.at(TokenKind::Dot) {
      if !self.at(TokenKind::Identifier) || self.peek_kind() != TokenKind::Dot {
        return Err(self.missing("C246", "Expected a variant such as .Name, a value such as 3 or _"));
      }
      qualifier = Some(self.take_name()?);
    }
    self.expect(TokenKind::Dot)?;
    let variant = self.identifier()?;
    let (open, lists) = self.bindings()?;
    Ok(variants(start, qualifier.as_ref(), &variant, open, lists))
  }

  /// The pattern of `if let`, with its `=`. The dot of `.Some(x)` can be missing,
  /// because here a name alone cannot be a new variable. `peak fmt` writes it.
  pub(super) fn let_pattern(&mut self) -> Result<Pattern> {
    let start = self.current.span;
    let dot = self.take(TokenKind::Dot)?;
    if !self.at(TokenKind::Identifier) {
      return Err(self.missing("C215", "Expected an enum variant"));
    }
    let mut variant = self.take_name()?;
    let mut qualifier = None;
    if !dot && self.take(TokenKind::Dot)? {
      qualifier = Some(variant);
      variant = self.identifier()?;
    }
    let (open, lists) = self.bindings()?;
    self.expect(TokenKind::Assign)?;
    let mut patterns = variants(start, qualifier.as_ref(), &variant, open, lists);
    match patterns.pop() {
      Some(pattern) if patterns.is_empty() => Ok(pattern),
      _ => Err(error(open, "C246", "An 'if let' takes one variant. Use 'match' to join several with '|'")),
    }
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
        patterns = self.alternatives()?;
      }
      if !self.take(TokenKind::FatArrow)? {
        return Err(self.missing("C110", "Expected '=>'"));
      }
    }
    let body = Rc::new(self.value_body()?);
    arms.extend(patterns.into_iter().map(|pattern| Arm { pattern, body: Rc::clone(&body) }));
    Ok(())
  }
}
