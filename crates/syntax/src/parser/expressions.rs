//! Operators and everything that continues an expression.

use peak_source::{Result, Span};

use super::Parser;
use super::bindings::check_opened;
use crate::ast::{BinaryOperator, Body, Expr, ExprKind, Lambda, Name, Parameter, Text};
use crate::error;
use crate::lexer::TokenKind;

const NESTING: u32 = 128;
/// A precedence that no binary operator reaches.
pub(super) const POSTFIX_ONLY: u32 = 100;

/// The operator of a token and how strongly it binds.
fn operator(kind: TokenKind) -> Option<(u32, BinaryOperator)> {
  use BinaryOperator as B;
  use TokenKind as K;
  Some(match kind {
    K::Star => (9, B::Multiply),
    K::Slash => (9, B::Divide),
    K::Percent => (9, B::Remainder),
    K::Plus => (8, B::Add),
    K::Minus => (8, B::Subtract),
    K::ShiftLeft => (7, B::ShiftLeft),
    K::ShiftRight => (7, B::ShiftRight),
    K::Ampersand => (6, B::BitAnd),
    K::Caret => (5, B::BitXor),
    K::Pipe => (4, B::BitOr),
    K::Equal => (COMPARISON, B::Equal),
    K::Different => (COMPARISON, B::Different),
    K::LessEqual => (COMPARISON, B::LessEqual),
    K::GreaterEqual => (COMPARISON, B::GreaterEqual),
    K::Less => (COMPARISON, B::Less),
    K::Greater => (COMPARISON, B::Greater),
    K::And => (2, B::And),
    K::Or => (1, B::Or),
    _ => return None,
  })
}

/// The precedence of `==`, `<` and the others of their kind.
const COMPARISON: u32 = 3;
const CHAINED: &str =
  "A comparison cannot follow another. Write 'a < b && b < c', or parentheses as in '(a < b) == c'";

impl Parser<'_> {
  /// An expression that starts at the current token, with the rest to fill in.
  pub(super) fn node(&self, kind: ExprKind) -> Expr {
    let span = self.current.span;
    Expr { start: span, mark: span, after: Span::default(), close: Span::default(), end: 0, kind }
  }

  /// The node ends before the current token.
  pub(super) fn finish(&self, node: &mut Expr) {
    node.after = self.current.span;
    node.end = self.last_end;
  }

  /// A node that continues `left`, with the current token as its mark.
  fn continued(&self, start: Span, kind: ExprKind) -> Expr {
    let mut result = self.node(kind);
    result.start = start;
    result
  }

  /// Only the operators that bind more than `precedence` are taken.
  pub(super) fn expression(&mut self, precedence: u32) -> Result<Expr> {
    if self.nesting > NESTING {
      return Err(self.fail("C105", "Expression nesting limit exceeded"));
    }
    self.nesting += 1;
    // The body of a lambda takes the rest of the expression.
    let result = if self.at_lambda() { self.lambda()? } else { self.operators(precedence)? };
    self.nesting -= 1;
    Ok(result)
  }

  fn operators(&mut self, precedence: u32) -> Result<Expr> {
    let mut left = self.primary()?;
    let mut compared = false;
    loop {
      self.join_shift()?;
      left = match self.current.kind {
        TokenKind::Dot => self.member(left)?,
        TokenKind::OpenBracket => self.index(left)?,
        TokenKind::OpenParen => self.call(left)?,
        TokenKind::Bang | TokenKind::Question => self.postfix(left)?,
        _ if precedence == 0 && self.word("catch") => self.catch(left)?,
        kind => match operator(kind) {
          Some((rank, operator)) if rank > precedence => {
            if rank == COMPARISON && compared {
              return Err(self.fail("C211", CHAINED));
            }
            compared = rank == COMPARISON;
            self.binary(left, rank, operator)?
          }
          _ => return Ok(left),
        },
      };
    }
  }

  /// Joins adjacent characters of `>>` and `>>=` where a type cannot appear.
  fn join_shift(&mut self) -> Result<()> {
    if !self.at(TokenKind::Greater) {
      return Ok(());
    }
    let next = self.peek();
    let joined = match next.kind {
      TokenKind::Greater => TokenKind::ShiftRight,
      TokenKind::GreaterEqual => TokenKind::ShiftRightAssign,
      _ => return Ok(()),
    };
    if next.span.offset != self.current.span.offset + 1 {
      return Ok(());
    }
    let mut span = self.current.span;
    self.advance()?;
    span.length += self.current.span.length;
    self.current.kind = joined;
    self.current.span = span;
    Ok(())
  }

  fn member(&mut self, left: Expr) -> Result<Expr> {
    let start = left.start;
    let mut next = self.continued(start, ExprKind::Boolean(false));
    self.advance()?;
    if matches!(self.current.kind, TokenKind::Integer(_) | TokenKind::Float(_)) {
      return self.tuple_member(left, next.mark);
    }
    let left = Box::new(left);
    if self.word("await") {
      next.kind = ExprKind::Await { left };
      self.advance()?;
    } else {
      let generic = self.at(TokenKind::Identifier) && self.generic_before(&[TokenKind::OpenParen]);
      let (name, ty) = self.typed_name(generic, Self::identifier)?;
      next.kind = ExprKind::Member { left, name, ty };
    }
    self.finish(&mut next);
    Ok(next)
  }

  /// The position in `value.0` becomes a three digit name. The lexer reads the
  /// end of `value.0.1` as one float, so split it.
  fn tuple_member(&mut self, mut left: Expr, mark: Span) -> Result<Expr> {
    let token = self.current.span;
    let Some(text) = self.lexer.text_at(token) else {
      return Err(error(token, "C101", "Expected a tuple position"));
    };
    let point = if matches!(self.current.kind, TokenKind::Float(_)) { text.find('.') } else { None };
    let digits = |part: &str| part.bytes().all(|c| c.is_ascii_digit());
    let parts = match point.and_then(|at| text.split_at_checked(at)) {
      Some((first, rest)) => [Some(first), rest.strip_prefix('.')],
      None => [Some(text), None],
    };
    if !parts.iter().flatten().all(|part| digits(part)) {
      return Err(error(token, "C101", "Expected a tuple position"));
    }
    self.advance()?;
    for part in parts.into_iter().flatten().filter(|part| !part.is_empty()) {
      // As strtoul, which stops at the largest number.
      let index: u64 = part.parse().unwrap_or(u64::MAX);
      let name = Name { text: Text::from(format!("{index:03}")), span: token, after: self.current.span };
      let start = left.start;
      let kind = ExprKind::Member { left: Box::new(left), name, ty: None };
      left = Expr { start, mark, after: self.current.span, close: Span::default(), end: self.last_end, kind };
    }
    Ok(left)
  }

  fn index(&mut self, left: Expr) -> Result<Expr> {
    let mut next = self.continued(left.start, ExprKind::Boolean(false));
    self.advance()?;
    let index = Box::new(self.expression(0)?);
    self.expect(TokenKind::CloseBracket)?;
    next.kind = ExprKind::Index { left: Box::new(left), index };
    self.finish(&mut next);
    Ok(next)
  }

  fn call(&mut self, left: Expr) -> Result<Expr> {
    let mut next = self.continued(left.start, ExprKind::Boolean(false));
    let (arguments, close) = self.arguments()?;
    next.close = close;
    next.kind = ExprKind::Call { left: Box::new(left), arguments };
    self.finish(&mut next);
    Ok(next)
  }

  /// From the opening parenthesis. Gives the closing one too.
  pub(super) fn arguments(&mut self) -> Result<(Vec<Expr>, Span)> {
    self.advance()?;
    let mut arguments = Vec::new();
    if !self.at(TokenKind::CloseParen) {
      loop {
        arguments.push(self.argument()?);
        if !self.take(TokenKind::Comma)? {
          break;
        }
      }
    }
    let close = self.current.span;
    self.expect(TokenKind::CloseParen)?;
    Ok((arguments, close))
  }

  fn argument(&mut self) -> Result<Expr> {
    if self.at(TokenKind::Spread) {
      let mut result = self.node(ExprKind::Boolean(false));
      self.advance()?;
      let value = self.expression(0)?;
      (result.after, result.end) = (value.after, value.end);
      result.kind = ExprKind::Spread { value: Box::new(value) };
      return Ok(result);
    }
    if !self.at(TokenKind::Identifier) || self.peek_kind() != TokenKind::Colon {
      return self.expression(0);
    }
    let mut result = self.node(ExprKind::Boolean(false));
    let name = self.take_name()?;
    self.expect(TokenKind::Colon)?;
    let value = self.expression(0)?;
    (result.after, result.end) = (value.after, value.end);
    result.kind = ExprKind::Named { name, value: Box::new(value) };
    Ok(result)
  }

  /// `value!` or `value?`.
  fn postfix(&mut self, left: Expr) -> Result<Expr> {
    let start = left.start;
    let left = Box::new(left);
    let kind =
      if self.at(TokenKind::Bang) { ExprKind::Unwrap { left } } else { ExprKind::Propagate { left } };
    let mut next = self.continued(start, kind);
    self.advance()?;
    self.finish(&mut next);
    Ok(next)
  }

  fn catch(&mut self, left: Expr) -> Result<Expr> {
    let mut next = self.continued(left.start, ExprKind::Boolean(false));
    self.advance()?;
    let mut name = None;
    let binds = !self.at_shape()
      && !self.struct_name()
      && self.at(TokenKind::Identifier)
      && self.peek_kind() == TokenKind::OpenBrace;
    let body = if binds {
      name = Some(self.identifier()?);
      self.value_body()?
    } else if self.at(TokenKind::OpenBrace) {
      self.value_body()?
    } else {
      let start = self.current.span;
      let value = Some(Box::new(self.expression(0)?));
      Body { start, close: Span::default(), statements: Vec::new(), value }
    };
    next.kind = ExprKind::Catch { left: Box::new(left), name, body };
    self.finish(&mut next);
    Ok(next)
  }

  fn binary(&mut self, left: Expr, rank: u32, operator: BinaryOperator) -> Result<Expr> {
    let mut next = self.continued(left.start, ExprKind::Boolean(false));
    self.advance()?;
    let right = Box::new(self.expression(rank)?);
    next.kind = ExprKind::Binary { operator, left: Box::new(left), right };
    self.finish(&mut next);
    Ok(next)
  }

  /// `async { ... }` calls an anonymous function without parameters.
  pub(super) fn async_block(&mut self) -> Result<Expr> {
    let mut function = self.node(ExprKind::Boolean(false));
    self.advance()?;
    function.mark = self.current.span;
    let body = self.returning_body()?;
    self.finish(&mut function);
    let lambda = Lambda {
      is_async: true,
      parameters: Vec::new(),
      has_rest: false,
      result: None,
      converts_result: false,
      error: None,
      body,
    };
    function.kind = ExprKind::Lambda(Box::new(lambda));
    let mut call = self.node(ExprKind::Boolean(false));
    (call.start, call.mark, call.close) = (function.start, function.start, function.start);
    call.kind = ExprKind::Call { left: Box::new(function), arguments: Vec::new() };
    Ok(call)
  }

  fn lambda(&mut self) -> Result<Expr> {
    let mut result = self.node(ExprKind::Boolean(false));
    let is_async = self.word("async") && self.peek_kind() != TokenKind::FatArrow;
    if is_async {
      self.advance()?;
    }
    let (mut parameters, mut opened) = (Vec::new(), Vec::new());
    let mut returns = None;
    let mut converts_result = false;
    let mut fails = None;
    let mut has_rest = false;
    if self.take(TokenKind::OpenParen)? {
      while !self.at(TokenKind::CloseParen) {
        has_rest = self.take(TokenKind::Spread)?;
        let name = if has_rest { self.identifier()? } else { self.parameter_name(&mut opened)? };
        let ty = if self.take(TokenKind::Colon)? {
          if self.converts()? {
            let message =
              "An anonymous function takes its exact type. Write 'from' in a function with a name";
            return Err(self.fail("C213", message));
          }
          Some(self.annotation()?)
        } else {
          None
        };
        parameters.push(Parameter { name, ty, converts: false, is_note: false, fallback: None });
        if !self.take(TokenKind::Comma)? {
          break;
        }
        if has_rest && !self.at(TokenKind::CloseParen) {
          return Err(
            self.fail("C371", "'...' goes before the last parameter, which takes all that is left"),
          );
        }
      }
      self.expect(TokenKind::CloseParen)?;
      check_opened(&parameters, &opened)?;
      if self.take(TokenKind::Arrow)? {
        converts_result = self.converts()?;
        returns = Some(self.annotation()?);
        if self.take(TokenKind::Bang)? {
          fails = Some(self.annotation()?);
        }
      }
    } else {
      parameters.push(Parameter {
        name: self.identifier()?,
        ty: None,
        converts: false,
        is_note: false,
        fallback: None,
      });
    }
    result.mark = self.current.span;
    if !self.take(TokenKind::FatArrow)? {
      return Err(self.missing("C110", "Expected '=>'"));
    }
    let mut body = self.returning_body()?;
    body.statements.splice(0..0, opened);
    self.finish(&mut result);
    result.kind = ExprKind::Lambda(Box::new(Lambda {
      is_async,
      parameters,
      has_rest,
      result: returns,
      converts_result,
      error: fails,
      body,
    }));
    Ok(result)
  }
}
