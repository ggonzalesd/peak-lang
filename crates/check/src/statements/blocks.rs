//! Statements in order, and the values of bodies.

use crate::base::error;
use crate::recovery::consequence;
use crate::state::{Checker, Exits};
use crate::statements::assign::Assignment;
use peak_bytecode::program::{Type, types};
use peak_ir::Op;
use peak_source::{Result, Span};
use peak_syntax::ast::{Body, Expr, ExprKind, Statement, StatementKind};

/// A `Body`, or a single value that stands for one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BodyRef<'t> {
  pub statements: &'t [Statement],
  pub value: Option<&'t Expr>,
  pub close: Span,
  /// The body of an anonymous function. Its returns can tell what it gives.
  pub lambda: bool,
}

impl<'t> From<&'t Body> for BodyRef<'t> {
  fn from(body: &'t Body) -> Self {
    Self { statements: &body.statements, value: body.value.as_deref(), close: body.close, lambda: false }
  }
}

impl<'t> Checker<'t> {
  /// `EMPTY` when the body always exits. A block without a final value
  /// produces void. A discarded body leaves nothing on the operand stack.
  pub(crate) fn body_value(
    &mut self,
    body: BodyRef<'t>,
    expected: Type,
    discarded: bool,
    exits: &mut Exits,
  ) -> Result<Type> {
    *exits = Exits::FALLS;
    self.block_level += 1;
    let closers = self.closers.len();
    let failures = self.problems.count;
    self.statements(body.statements, exits);
    let failed = self.problems.count > failures;
    let mut result = types::EMPTY;
    if !exits.falls {
      if let Some(value) = body.value {
        return Err(self.unless_damaged(error(value.start, "C214", "Unreachable statement")));
      }
    } else if discarded {
      if let Some(value) = body.value {
        *exits = exits.then(self.discard_value(value)?);
      }
    } else if let Some(value) = body.value {
      let expected = if body.lambda { self.lambda_context(value)? } else { expected };
      if failed {
        // Its own errors count here, where the failure is still known.
        self.attempt(|checker| checker.expected_expression(value, expected));
      } else {
        result = self.expected_expression(value, expected)?;
      }
    } else {
      self.emit(Op::Unit, types::VOID, body.close);
      result = types::VOID;
    }
    self.end_closers(closers, exits.falls && !failed, body.close)?;
    self.block_level -= 1;
    // A return that failed could be why the body gives no value.
    if failed && !discarded { Err(consequence()) } else { Ok(result) }
  }

  fn statements(&mut self, statements: &'t [Statement], exits: &mut Exits) {
    for statement in statements {
      if !exits.falls {
        let problem = error(statement.start, "C214", "Unreachable statement");
        self.report(*self.unless_damaged(problem));
      }
      *exits = exits.then(self.guarded_statement(statement));
    }
  }

  pub(crate) fn discard_value(&mut self, node: &'t Expr) -> Result<Exits> {
    if self.assertion(node)? {
      return Ok(Exits::FALLS);
    }
    match node.kind {
      ExprKind::Match { .. } => {
        let mut exits = Exits::NONE;
        self.match_value(node, true, &mut exits)?;
        return Ok(exits);
      }
      ExprKind::Using { ref name, ref value, body: None } => {
        self.using_rest(name, value)?;
        return Ok(Exits::FALLS);
      }
      ExprKind::Using { body: Some(_), .. } | ExprKind::Block(_) => {
        let mut exits = Exits::NONE;
        self.scoped_value(node, None, true, &mut exits)?;
        return Ok(exits);
      }
      ExprKind::Call { .. }
      | ExprKind::Await { .. }
      | ExprKind::Unwrap { .. }
      | ExprKind::Propagate { .. }
      | ExprKind::Catch { .. } => {}
      // The result of a generic function can be void.
      _ if self.in_version() => {}
      _ => return Err(error(node.start, "C286", "This expression has no effect")),
    }
    let ty = self.expected_expression(node, types::EMPTY)?;
    if matches!(self.kind(ty), Some(crate::state::Kind::Result)) {
      return Err(error(node.whole(), "C285", "Handle this Result with '?', '!' or catch"));
    }
    if matches!(self.kind(ty), Some(crate::state::Kind::Task)) {
      let message = match self.kind(self.payload_type(ty, 0)) {
        Some(crate::state::Kind::Result) => {
          "Nobody has this task. Await it, keep it in a variable or ignore it with 'const _ ='"
        }
        _ => "Nobody has this task. Await it, keep it in a variable or use '.detach()'",
      };
      return Err(error(node.whole(), "C338", message));
    }
    self.emit(Op::Drop, types::EMPTY, node.start);
    Ok(Exits::FALLS)
  }

  pub(crate) fn statement(&mut self, node: &'t Statement) -> Result<Exits> {
    match &node.kind {
      StatementKind::If(_) | StatementKind::Test(_) => return self.conditional(node),
      StatementKind::Expect { .. } => return self.expectation(node),
      StatementKind::Loop(repeated) => return self.repetition(repeated, node.start, None),
      StatementKind::Break(label) => return self.loop_exit(label.as_ref(), true, node.start),
      StatementKind::Continue(label) => return self.loop_exit(label.as_ref(), false, node.start),
      StatementKind::Yield(value) => return self.give(value, node.start),
      StatementKind::Return(_) | StatementKind::Fail(_) => return self.function_exit(node),
      StatementKind::Let(declared) => self.declaration(declared, node.start)?,
      StatementKind::Assign { target, operator, mark, value } => {
        let assignment = Assignment { target, operator: *operator, mark: *mark, value };
        self.assignment(assignment)?;
      }
      StatementKind::Expression { value, .. } => return self.discard_value(value),
    }
    Ok(Exits::FALLS)
  }

  pub(crate) fn block(&mut self, statements: &'t [Statement]) -> Exits {
    let saved = self.locals.len();
    let mut exits = Exits::FALLS;
    self.block_level += 1;
    let closers = self.closers.len();
    let failures = self.problems.count;
    self.statements(statements, &mut exits);
    let falls = exits.falls && self.problems.count == failures;
    let end = statements.last().map_or_else(Span::default, |last| last.start);
    self.attempt(|checker| checker.end_closers(closers, falls, end));
    self.block_level -= 1;
    self.locals.truncate(saved);
    exits
  }
}
