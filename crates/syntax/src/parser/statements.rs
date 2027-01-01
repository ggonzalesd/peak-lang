//! Statements, blocks and loops.

use peak_source::{Result, Span};

use super::Parser;
use crate::ast::{
  BinaryOperator, Binding, Block, Body, Condition, Conditional, Expr, ExprKind, Let, Loop, LoopKind, Name,
  Statement, StatementKind, Transfer,
};
use crate::lexer::TokenKind;

/// The operator of a compound assignment.
fn assignment_operator(kind: TokenKind) -> Option<BinaryOperator> {
  use BinaryOperator as B;
  use TokenKind as K;
  Some(match kind {
    K::AddAssign => B::Add,
    K::SubtractAssign => B::Subtract,
    K::MultiplyAssign => B::Multiply,
    K::DivideAssign => B::Divide,
    K::RemainderAssign => B::Remainder,
    K::AndAssign => B::BitAnd,
    K::OrAssign => B::BitOr,
    K::XorAssign => B::BitXor,
    K::ShiftLeftAssign => B::ShiftLeft,
    K::ShiftRightAssign => B::ShiftRight,
    _ => return None,
  })
}

impl Parser<'_> {
  fn statement_keyword(&self) -> bool {
    ["let", "const", "if", "loop", "for", "return", "fail", "break", "continue"]
      .iter()
      .any(|word| self.word(word))
      || self.at(TokenKind::Label)
  }

  /// A final expression without a semicolon becomes the value of the body.
  pub(super) fn value_body(&mut self) -> Result<Body> {
    let mut body =
      Body { start: self.current.span, close: Span::default(), statements: Vec::new(), value: None };
    if !self.take(TokenKind::OpenBrace)? {
      body.value = Some(Box::new(self.expression(0)?));
      return Ok(body);
    }
    self.enter_block()?;
    while !self.at(TokenKind::CloseBrace) && body.value.is_none() {
      let start = self.mark();
      if let Err(problem) = self.body_part(&mut body) {
        self.recover(start, problem)?;
      }
    }
    body.close = self.current.span;
    self.expect(TokenKind::CloseBrace)?;
    self.block_depth -= 1;
    Ok(body)
  }

  /// A statement, or the value at the end.
  fn body_part(&mut self, body: &mut Body) -> Result<()> {
    self.missing_brace()?;
    if self.statement_keyword() {
      body.statements.push(self.statement()?);
      return Ok(());
    }
    let value = self.expression(0)?;
    if self.at(TokenKind::CloseBrace) {
      body.value = Some(Box::new(value));
    } else {
      body.statements.push(self.expression_statement(value)?);
    }
    Ok(())
  }

  fn missing_brace(&mut self) -> Result<()> {
    if self.at(TokenKind::Eof) || self.at_declaration() {
      return Err(self.fail("C100", "Expected '}'"));
    }
    Ok(())
  }

  pub(super) fn block(&mut self) -> Result<Block> {
    let mut statements = Vec::new();
    self.expect(TokenKind::OpenBrace)?;
    self.enter_block()?;
    while !self.take(TokenKind::CloseBrace)? {
      self.missing_brace()?;
      let start = self.mark();
      match self.statement() {
        Ok(statement) => statements.push(statement),
        Err(problem) => self.recover(start, problem)?,
      }
    }
    self.block_depth -= 1;
    Ok(statements)
  }

  pub(super) fn statement(&mut self) -> Result<Statement> {
    // Block depth already limits statements nested inside expressions.
    let saved = std::mem::take(&mut self.nesting);
    let result = self.simple_statement()?;
    self.nesting = saved;
    Ok(result)
  }

  fn simple_statement(&mut self) -> Result<Statement> {
    let start = self.current.span;
    if self.word("import") && self.peek_kind() == TokenKind::OpenBrace {
      return Err(self.fail("C207", "Write imports as from \"module\" import { name };"));
    }
    if self.at_test() {
      return Err(self.fail("C327", "A test goes at the top level or inside a describe"));
    }
    if self.at(TokenKind::Label) || self.word("for") || self.word("loop") {
      let kind = StatementKind::Loop(self.repetition()?);
      return Ok(Statement { start, kind });
    }
    if self.at_block_assert() {
      let value = self.expression(0)?;
      let body = self.block()?;
      return Ok(Statement { start, kind: StatementKind::Expect { value, body } });
    }
    if self.word("if") {
      self.advance()?;
      let kind = StatementKind::If(self.conditional()?);
      return Ok(Statement { start, kind });
    }
    let kind = if self.word("break") || self.word("continue") {
      self.jump()?
    } else if self.word("return") || self.word("fail") {
      self.leave()?
    } else if self.word("let") || self.word("const") {
      StatementKind::Let(self.declaration()?)
    } else {
      let value = self.expression(0)?;
      return self.expression_statement(value);
    };
    self.end_statement()?;
    Ok(Statement { start, kind })
  }

  /// `break` or `continue`, perhaps with a label.
  fn jump(&mut self) -> Result<StatementKind> {
    let exits = self.word("break");
    self.advance()?;
    let label = if self.at(TokenKind::Label) { Some(self.take_name()?) } else { None };
    Ok(if exits { StatementKind::Break(label) } else { StatementKind::Continue(label) })
  }

  /// `return` or `fail`.
  fn leave(&mut self) -> Result<StatementKind> {
    let fails = self.word("fail");
    self.advance()?;
    if !self.at(TokenKind::Semicolon) {
      let value = self.transfer()?;
      return Ok(if fails { StatementKind::Fail(value) } else { StatementKind::Return(Some(value)) });
    }
    if fails {
      return Err(self.fail("C104", "Expected an expression"));
    }
    Ok(StatementKind::Return(None))
  }

  fn declaration(&mut self) -> Result<Let> {
    let constant = self.word("const");
    self.advance()?;
    let binding = if self.take(TokenKind::OpenParen)? {
      Binding::Tuple(self.tuple_names()?)
    } else {
      Binding::One(self.identifier()?)
    };
    let ty = if self.take(TokenKind::Colon)? { Some(self.annotation()?) } else { None };
    self.expect(TokenKind::Assign)?;
    let value = self.transfer()?;
    Ok(Let { binding, constant, exported: false, ty, value })
  }

  fn transfer(&mut self) -> Result<Transfer> {
    if !self.word("move") || self.peek_kind() != TokenKind::Identifier {
      return Ok(Transfer::Value(self.expression(0)?));
    }
    self.advance()?;
    let moved = self.take_name()?;
    if !self.at(TokenKind::Semicolon) {
      return Err(self.fail("C281", "A move must transfer a whole binding"));
    }
    Ok(Transfer::Move(moved))
  }

  /// The names of a tuple, after its opening parenthesis.
  fn tuple_names(&mut self) -> Result<Vec<Name>> {
    let mut names = Vec::new();
    loop {
      names.push(self.identifier()?);
      if !self.take(TokenKind::Comma)? {
        break;
      }
    }
    self.expect(TokenKind::CloseParen)?;
    Ok(names)
  }

  fn expression_statement(&mut self, value: Expr) -> Result<Statement> {
    let start = value.start;
    let mark = self.current.span;
    let operator = assignment_operator(self.current.kind);
    let kind = if operator.is_some() || self.at(TokenKind::Assign) {
      self.advance()?;
      let assigned =
        if operator.is_some() { Transfer::Value(self.expression(0)?) } else { self.transfer()? };
      StatementKind::Assign { target: value, operator, mark, value: assigned }
    } else {
      // A match ends with a brace like the other control statements.
      let ends = matches!(
        value.kind,
        ExprKind::Match { .. } | ExprKind::Block(_) | ExprKind::Using { body: Some(_), .. }
      ) && !self.at(TokenKind::Semicolon);
      let kind = StatementKind::Expression { value, mark };
      if ends {
        return Ok(Statement { start, kind });
      }
      kind
    };
    self.end_statement()?;
    Ok(Statement { start, kind })
  }

  /// What follows `if`.
  fn conditional(&mut self) -> Result<Conditional> {
    let condition = if self.word("let") {
      self.advance()?;
      let pattern = self.let_pattern()?;
      Condition::Pattern { pattern, value: self.expression(0)? }
    } else {
      Condition::Value(self.expression(0)?)
    };
    let body = self.block()?;
    let mut otherwise = Vec::new();
    if self.word("else") {
      self.advance()?;
      if !self.word("if") {
        otherwise = self.block()?;
      } else {
        let start = self.current.span;
        self.enter_block()?;
        self.advance()?;
        let nested = self.conditional()?;
        self.block_depth -= 1;
        otherwise.push(Statement { start, kind: StatementKind::If(nested) });
      }
    }
    Ok(Conditional { condition, body, otherwise })
  }

  /// What follows `for` when `at_each` is true.
  pub(super) fn each(&mut self) -> Result<LoopKind> {
    let binding = if self.take(TokenKind::OpenParen)? {
      Binding::Tuple(self.tuple_names()?)
    } else {
      Binding::One(self.take_name()?)
    };
    // The `in`.
    self.advance()?;
    let value = self.expression(0)?;
    let inclusive = self.at(TokenKind::RangeInclusive);
    if !inclusive && !self.at(TokenKind::Range) {
      if !self.at(TokenKind::OpenBrace) {
        return Err(self.fail("C108", "Expected '..' or '..='"));
      }
      return Ok(LoopKind::Each { binding, value });
    }
    let Binding::One(name) = binding else {
      return Err(self.fail("C108", "A range gives one value, not a tuple"));
    };
    self.advance()?;
    let last = self.expression(0)?;
    Ok(LoopKind::Range { name, first: value, last, inclusive })
  }

  /// `loop`, `for` or a label before them.
  fn repetition(&mut self) -> Result<Loop> {
    let mut label = None;
    if self.at(TokenKind::Label) {
      label = Some(self.take_name()?);
      self.expect(TokenKind::Colon)?;
      if !self.word("loop") && !self.word("for") {
        return Err(self.fail("C109", "Expected 'for' or 'loop' after label"));
      }
    }
    let forever = self.word("loop");
    self.advance()?;
    let kind = if forever {
      LoopKind::Forever
    } else if self.at_each() {
      self.each()?
    } else {
      LoopKind::While(self.expression(0)?)
    };
    Ok(Loop { label, kind, body: self.block()? })
  }
}
