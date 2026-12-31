//! `test` and `describe`.

use peak_source::{Result, Span};

use super::Parser;
use crate::ast::{Expr, ExprKind, Loop, Statement, StatementKind, TestKind, TestNode, Text};
use crate::error;
use crate::lexer::TokenKind;

/// What the modifiers say.
struct Modifiers {
  kind: TestKind,
  reason: Option<Text>,
  timeout: Option<u32>,
  condition: Option<Expr>,
}

impl Parser<'_> {
  pub(super) fn plain_text(&mut self, expected: &str) -> Result<Text> {
    let mut start = self.current.span;
    if self.at(TokenKind::Text) {
      let text = self.string_literal()?;
      if let ExprKind::Text(value) = &text.kind {
        return Ok(value.clone());
      }
      start = text.start;
    }
    Err(error(start, "C327", format!("Expected {expected}")))
  }

  fn test_modifier(&mut self, test: &mut Modifiers) -> Result<()> {
    let name = self.identifier()?;
    if test.kind == TestKind::Group {
      return Err(error(name.span, "C327", "A describe has no modifiers. Add them to its tests"));
    }
    if &*name.text == "timeout" {
      self.expect(TokenKind::OpenParen)?;
      let time = match self.current.kind {
        TokenKind::Integer(number) if number != 0 && number <= i32::MAX as u64 => number as u32,
        _ => return Err(self.fail("C327", "Expected the time in milliseconds")),
      };
      test.timeout = Some(time);
      self.advance()?;
      return self.expect(TokenKind::CloseParen);
    }
    if test.kind != TestKind::Normal || test.condition.is_some() {
      return Err(error(name.span, "C327", "Only .timeout goes with another modifier"));
    }
    match &*name.text {
      "skip" => {
        test.kind = TestKind::Skip;
        if !self.take(TokenKind::OpenParen)? {
          return Ok(());
        }
        test.reason = Some(self.plain_text("the reason as plain text")?);
        self.expect(TokenKind::CloseParen)?;
      }
      "skip_if" => {
        self.expect(TokenKind::OpenParen)?;
        test.condition = Some(self.expression(0)?);
        if self.take(TokenKind::Comma)? {
          test.reason = Some(self.plain_text("the reason as plain text")?);
        }
        self.expect(TokenKind::CloseParen)?;
      }
      "only" => test.kind = TestKind::Only,
      "todo" => test.kind = TestKind::Todo,
      "failing" => test.kind = TestKind::Failing,
      unknown => {
        let message =
          format!("Unknown modifier '{unknown}'. Use skip, skip_if, only, todo, failing or timeout");
        return Err(error(name.span, "C327", message));
      }
    }
    Ok(())
  }

  pub(super) fn test_statement(&mut self) -> Result<Statement> {
    let start = self.current.span;
    let group = self.word("describe");
    let kind = if group { TestKind::Group } else { TestKind::Normal };
    let mut modifiers = Modifiers { kind, reason: None, timeout: None, condition: None };
    self.advance()?;
    while self.take(TokenKind::Dot)? {
      self.test_modifier(&mut modifiers)?;
    }
    let test = self.named_test(modifiers)?;
    Ok(Statement { start, kind: StatementKind::Test(Box::new(test)) })
  }

  /// The rest of a test, from its name.
  fn named_test(&mut self, modifiers: Modifiers) -> Result<TestNode> {
    let Modifiers { kind, reason, timeout, condition } = modifiers;
    let start = self.current.span;
    if !self.at(TokenKind::Text) {
      return Err(self.fail("C327", "Expected the name of the test"));
    }
    let written = self.current.text;
    let title = self.string_literal()?;
    let name = match &title.kind {
      ExprKind::Text(value) => value.clone(),
      _ => Text::from(written),
    };
    if name.is_empty() {
      return Err(error(start, "C327", "Expected the name of the test"));
    }
    let cases_start = Span::default();
    let mut test = TestNode {
      kind,
      name,
      reason,
      stops: None,
      timeout,
      title,
      condition,
      cases: None,
      cases_start,
      body: vec![],
    };
    if kind != TestKind::Todo && kind != TestKind::Group {
      if self.word("stops") {
        self.advance()?;
        test.stops = Some(self.plain_text("the error message as plain text")?);
      }
      if self.word("for") {
        test.cases_start = self.current.span;
        self.advance()?;
        if !self.at_each() {
          return Err(self.fail("C327", "Write the cases as for name in list"));
        }
        test.cases = Some(Loop { label: None, kind: self.each()?, body: Vec::new() });
      }
    }
    if !matches!(test.title.kind, ExprKind::Text(_)) && test.cases.is_none() {
      return Err(error(start, "C327", "Only the name of a test with 'for' can have values"));
    }
    match kind {
      TestKind::Todo => self.end_statement()?,
      TestKind::Group => test.body = self.group_body()?,
      _ => test.body = self.block()?,
    }
    Ok(test)
  }

  fn group_body(&mut self) -> Result<Vec<Statement>> {
    let mut statements = Vec::new();
    self.expect(TokenKind::OpenBrace)?;
    self.enter_block()?;
    while !self.take(TokenKind::CloseBrace)? {
      if self.at(TokenKind::Eof) {
        return Err(self.fail("C100", "Expected '}'"));
      }
      let start = self.mark();
      let statement = if self.at_test() { self.test_statement() } else { self.statement() };
      match statement {
        Ok(statement) => statements.push(statement),
        Err(problem) => self.recover(start, problem)?,
      }
    }
    self.block_depth -= 1;
    Ok(statements)
  }
}
