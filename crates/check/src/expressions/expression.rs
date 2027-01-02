//! An expression and the chain of parts that continue it.

use crate::base::{error, internal};
use crate::state::{Chain, Checker, GroupId, Kind, Literal};
use peak_bytecode::program::{Type, types};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Expr, ExprKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChainKind {
  Member,
  Index,
  Call,
  Await,
  Unwrap,
  Propagate,
  Catch,
  Binary,
}

impl<'t> Checker<'t> {
  /// The group of the value escapes.
  pub(crate) fn expected_expression(&mut self, expr: &'t Expr, expected: Type) -> Result<Type> {
    let (result, group) = self.adapted_value(expr, expected)?;
    self.escape(group);
    self.as_expected(result, expected, expr.whole())
  }

  /// Passing or returning a struct gives the permissions of the target.
  pub(crate) fn as_expected(&mut self, result: Type, expected: Type, span: Span) -> Result<Type> {
    let list = self.is_list(result);
    let functions = result != expected
      && self.kind(result) == Some(Kind::Function)
      && self.kind(expected) == Some(Kind::Function);
    let same = self.layout(result) == self.layout(expected);
    if functions && !same && self.only_reads(result, expected, span)? {
      if !self.is_readonly_function(result) {
        let readonly = self.readonly_function(expected);
        self.function_access(readonly, span)?;
      }
      return Ok(expected);
    }
    if functions && same {
      if self.is_readonly_function(result) {
        return Ok(expected);
      }
      return self.function_access(expected, span);
    }
    if result == expected {
      return Ok(result);
    }
    if expected >= types::FIRST_ENUM && result >= types::FIRST_ENUM {
      self.check_access(result, expected, span)?;
    }
    if !(list || self.is_struct(result)) || self.layout(result) != self.layout(expected) {
      return Ok(result);
    }
    for index in 0..self.members(result).len() {
      if self.definition(expected).frozen.get(index).is_some_and(|frozen| *frozen) {
        continue;
      }
      let source = self.definition(result);
      let tracking = source.tracking_receiver;
      let frozen = source.frozen.get(index).is_some_and(|frozen| *frozen);
      let field = &self.members(result)[index];
      if frozen {
        let name = field.name.as_deref().unwrap_or("");
        return Err(error(span, "C273", format!("Cannot restore write access to field '{name}'")));
      }
      // Returning or passing an alias grants the callee the target permissions.
      if tracking && !field.readonly {
        self.mark_write(index);
      }
    }
    Ok(expected)
  }

  /// A value only becomes readonly with a copy, because someone else could
  /// still change it.
  fn check_access(&mut self, actual: Type, wanted: Type, span: Span) -> Result<()> {
    if self.kind(actual).is_none_or(|kind| !self.has_kind(wanted, kind))
      || self.has_kind(actual, Kind::Function)
    {
      return Ok(());
    }
    if self.is_readonly(actual) && self.layout(actual) == self.layout(wanted) {
      let what = match self.is_list(actual) {
        true => "This list".into(),
        false => format!("This '{}'", clip(&self.type_text(self.layout(actual)), 80)),
      };
      let interface = self.twin_interface().map(|name| format!(", because '{name}' is a readonly interface"));
      let message = format!(
        "{what} is readonly{}. Write .to_mutable() to have a copy that can change",
        interface.unwrap_or_default()
      );
      return Err(error(span, "C273", message));
    }
    let changes = !self.is_readonly(actual) && self.layout(actual) != wanted && !self.is_abstract(actual);
    if changes && self.readonly_type(actual, span)? == wanted {
      let message = match self.is_list(actual) {
        true => "This list can change. Write .to_readonly() to have a copy that cannot".into(),
        false => format!(
          "This '{}' can change. Write .to_readonly() to have a copy that cannot",
          clip(&self.type_text(actual), 80)
        ),
      };
      return Err(error(span, "C273", message));
    }
    Ok(())
  }

  /// Like `expected_expression`, but the group of the value does not escape.
  pub(crate) fn expression_value(&mut self, expr: &'t Expr, expected: Type) -> Result<(Type, GroupId)> {
    let (result, group) = self.adapted_value(expr, expected)?;
    Ok((self.as_expected(result, expected, expr.whole())?, group))
  }

  /// The value before it takes the permissions of the target.
  fn adapted_value(&mut self, expr: &'t Expr, expected: Type) -> Result<(Type, GroupId)> {
    let saved = self.expected;
    self.expected = expected;
    let mut result = self.expression(expr)?;
    result = self.adapt(result, self.literal, expected)?;
    if self.is_method(result) && self.kind(expected) == Some(Kind::Function) {
      result = self.method_value(result, expr.start)?;
    }
    self.expected = saved;
    Ok((result, self.origin))
  }

  /// What the context expects, if the chain ends here.
  pub(crate) fn final_type(&self, chain: &Chain) -> Type {
    if chain.next == chain.nodes.len() { self.expected } else { types::EMPTY }
  }

  /// Postfix and binary chains lean left. Visiting them as a list keeps long
  /// chains off the stack. The next node may complete the current one.
  pub(crate) fn expression(&mut self, expr: &'t Expr) -> Result<Type> {
    let mut nodes = vec![expr];
    let mut node = expr;
    while let Some(left) = left_of(node) {
      nodes.push(left);
      node = left;
    }
    nodes.reverse();
    let first = node;
    let mut chain = Chain { nodes, next: 1 };
    self.origin = 0;
    let before = self.region.len();
    let mut ty = self.primary(first, &mut chain)?;
    let mut constant = match first.kind {
      ExprKind::Integer { .. } | ExprKind::Float(..) => true,
      ExprKind::Unary { .. } => self.literal.constant,
      _ => false,
    };
    while let Some(&node) = chain.nodes.get(chain.next) {
      chain.next += 1;
      ty = self.continuation(ty, node, &mut chain, before, &mut constant)?;
    }
    self.literal = Literal { constant, first: before, last: self.region.len() };
    Ok(ty)
  }

  fn continuation(
    &mut self,
    ty: Type,
    node: &'t Expr,
    chain: &mut Chain<'t>,
    before: usize,
    constant: &mut bool,
  ) -> Result<Type> {
    if !matches!(node.kind, ExprKind::Binary { .. }) {
      *constant = false;
    }
    match &node.kind {
      ExprKind::Member { .. } => self.member(ty, node, chain),
      ExprKind::Index { .. } => self.index_value(ty, node),
      ExprKind::Call { .. } => {
        if self.kind(ty) == Some(Kind::Function) {
          return self.call_value(ty, node);
        }
        match self.method_of(ty) {
          Some((function, bound)) => self.call_function(function, node, bound, true),
          None => Err(error(node.mark, "C283", "Expected a function before the arguments")),
        }
      }
      ExprKind::Unwrap { .. } | ExprKind::Propagate { .. } => {
        let value = self.unwrap_value(ty, node)?;
        self.origin = 0;
        Ok(value)
      }
      ExprKind::Catch { name, body, .. } => {
        if !self.is_failure(ty) {
          return Err(error(node.mark, "C282", "Expected an Option or Result"));
        }
        let value = self.recover(ty, node.mark, body.into(), name.as_ref())?;
        self.origin = 0;
        Ok(value)
      }
      ExprKind::Binary { operator, right, .. } => {
        self.binary(ty, *operator, right, node.mark, before, constant)
      }
      ExprKind::Await { .. } => self.await_value(ty, node),
      _ => Err(internal("a part of an expression that nobody knows")),
    }
  }
}

fn left_of(expr: &Expr) -> Option<&Expr> {
  match &expr.kind {
    ExprKind::Member { left, .. }
    | ExprKind::Index { left, .. }
    | ExprKind::Call { left, .. }
    | ExprKind::Await { left }
    | ExprKind::Unwrap { left }
    | ExprKind::Propagate { left }
    | ExprKind::Catch { left, .. }
    | ExprKind::Binary { left, .. } => Some(left),
    _ => None,
  }
}

fn chain_kind(expr: &Expr) -> Option<ChainKind> {
  Some(match expr.kind {
    ExprKind::Member { .. } => ChainKind::Member,
    ExprKind::Index { .. } => ChainKind::Index,
    ExprKind::Call { .. } => ChainKind::Call,
    ExprKind::Await { .. } => ChainKind::Await,
    ExprKind::Unwrap { .. } => ChainKind::Unwrap,
    ExprKind::Propagate { .. } => ChainKind::Propagate,
    ExprKind::Catch { .. } => ChainKind::Catch,
    ExprKind::Binary { .. } => ChainKind::Binary,
    _ => return None,
  })
}

pub(crate) fn upcoming<'t>(chain: &Chain<'t>, kind: ChainKind) -> Option<&'t Expr> {
  chain.nodes.get(chain.next).copied().filter(|next| chain_kind(next) == Some(kind))
}

pub(crate) fn require<'t>(
  chain: &mut Chain<'t>,
  kind: ChainKind,
  span: Span,
  expected: char,
) -> Result<&'t Expr> {
  let Some(next) = upcoming(chain, kind) else {
    return Err(error(span, "C100", format!("Expected '{expected}'")));
  };
  chain.next += 1;
  Ok(next)
}
