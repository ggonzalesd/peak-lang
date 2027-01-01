//! A match on values and ranges.

use crate::base::{error, internal};
use crate::state::{Checker, Exits};
use crate::variables::hidden;
use peak_bytecode::program::{Type, types};
use peak_ir::{Comparison, Op, Slot, ValueCase};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Arm, Expr, ExprKind, PatternKind, ValuePattern};
use std::cmp::Ordering;

/// The value that a pattern looks at.
#[derive(Clone, Debug)]
pub(crate) struct Subject {
  pub ty: Type,
  /// The whole value of the match, with its type.
  pub slot: Slot,
  pub whole: Type,
  /// From the whole value to this one.
  pub path: Vec<Step>,
}

/// Goes inside a value. The type is the one of what it finds.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Step {
  Field(u32, Type),
  Payload(u32, Type),
}

impl Subject {
  pub(crate) fn new(ty: Type, slot: Slot) -> Self {
    Self { ty, slot, whole: ty, path: Vec::new() }
  }

  pub(crate) fn inside(&self, step: Step) -> Self {
    let (Step::Field(_, ty) | Step::Payload(_, ty)) = step;
    Self { ty, path: [self.path.as_slice(), &[step]].concat(), ..*self }
  }
}

impl<'t> Checker<'t> {
  pub(crate) fn read_subject(&mut self, subject: &Subject, span: Span) {
    self.read_slot(subject.whole, subject.slot, span);
    for step in &subject.path {
      match *step {
        Step::Field(index, ty) => self.emit(Op::Field(index), ty, span),
        Step::Payload(tag, ty) => self.emit(Op::Payload(tag), ty, span),
      };
    }
  }

  fn compare_choice(&mut self, subject: &Subject, value: &'t Expr, operator: Comparison) -> Result<()> {
    let ty = subject.ty;
    self.read_subject(subject, value.start);
    if self.expected_expression(value, ty)? != ty {
      let name = self.type_text(ty);
      let message = format!("Expected a value of type '{name}'");
      return Err(error(value.start, "C246", message));
    }
    self.emit(Op::Compare { operator, operand: ty }, types::BOOLEAN, value.start);
    Ok(())
  }

  pub(crate) fn test_choice(&mut self, subject: &Subject, choice: &'t ValuePattern) -> Result<()> {
    let ValuePattern { first, last, inclusive } = choice;
    let ty = subject.ty;
    let operator = if last.is_some() { Comparison::GreaterEqual } else { Comparison::Equal };
    self.compare_choice(subject, first, operator)?;
    let Some(last) = last else {
      return Ok(());
    };
    if ty == types::TEXT || ty == types::BOOLEAN {
      return Err(error(first.start, "C246", "Only numbers and chars have ranges"));
    }
    let operator = if *inclusive { Comparison::LessEqual } else { Comparison::Less };
    let (body, ()) = self.nested(|checker| checker.compare_choice(subject, last, operator))?;
    self.emit(Op::And(body), types::BOOLEAN, last.start);
    let order = order_values(first, last);
    if order == Ordering::Greater || (order == Ordering::Equal && !inclusive) {
      return Err(error(first.start, "C246", "This range has no values"));
    }
    Ok(())
  }

  /// A match with values instead of variants. The first arm that fits runs.
  pub(crate) fn match_choices(
    &mut self,
    subject: Type,
    node: &'t Expr,
    discarded: bool,
    exits: &mut Exits,
  ) -> Result<Type> {
    let ExprKind::Match { arms, .. } = &node.kind else {
      return Err(internal("not a match"));
    };
    let outer_count = self.locals.len();
    let slot = self.add_local(hidden(subject));
    let mut cases = Vec::with_capacity(arms.len() + 1);
    let mut result = types::EMPTY;
    // A bit for false and one for true.
    let mut truths = 0u32;
    let mut complete = false;
    let failures = self.problems.count;
    *exits = Exits::NONE;
    for (index, arm) in arms.iter().enumerate() {
      let start = arm.pattern.start;
      if complete {
        return Err(error(start, "C247", "Every value already has an arm"));
      }
      let (choices, rest): (&[ValuePattern], bool) = match &arm.pattern.kind {
        PatternKind::Values(choices) => (choices, false),
        PatternKind::Rest => (&[], true),
        PatternKind::Variant { .. } | PatternKind::Tuple(_) => {
          let name = self.type_text(subject);
          let message = format!("Expected a value of type '{}'", clip(&name, 160));
          return Err(error(start, "C246", message));
        }
      };
      let saved = self.locals.len();
      let (mut test, ()) = self.nested(|checker| {
        checker.arm_test(&Subject::new(subject, slot), choices, arms, index, &mut truths)
      })?;
      // After true and false there is nothing left to test.
      complete = rest || truths == 3;
      if complete {
        test.clear();
      }
      let value = self.attempt(|checker| {
        checker.nested(|checker| {
          result = checker.arm_value(&arm.body, result, discarded, exits)?;
          Ok(())
        })
      });
      self.problems.unclear |= value.is_none();
      let (body, ()) = value.unwrap_or_default();
      self.locals.truncate(saved);
      cases.push(ValueCase { test, body });
    }
    self.stop_after(failures)?;
    if !complete && subject == types::BOOLEAN && truths != 0 {
      let missed = if truths & 1 != 0 { "true" } else { "false" };
      return Err(error(node.close, "C249", format!("Missing match arm '{missed}'")));
    }
    if !complete {
      return Err(error(node.close, "C249", "Add the arm '_' for the other values"));
    }
    self.locals.truncate(outer_count);
    let ty = self.match_type(node, result, discarded)?;
    self.emit(Op::MatchValue { slot, cases }, ty, node.start);
    Ok(ty)
  }

  /// Whether any choice of the arm takes the value. `index` is its position.
  fn arm_test(
    &mut self,
    subject: &Subject,
    choices: &'t [ValuePattern],
    arms: &'t [Arm],
    index: usize,
    truths: &mut u32,
  ) -> Result<()> {
    for (position, choice) in choices.iter().enumerate() {
      if position == 0 {
        self.test_choice(subject, choice)?;
      } else {
        let (body, ()) = self.nested(|checker| checker.test_choice(subject, choice))?;
        self.emit(Op::Or(body), types::BOOLEAN, choice.first.start);
      }
      for (other, arm) in arms.iter().enumerate().take(index + 1) {
        let PatternKind::Values(earlier) = &arm.pattern.kind else {
          continue;
        };
        let limit = if other == index { position } else { earlier.len() };
        if earlier.iter().take(limit).any(|wide| covers(wide, choice)) {
          let message = "An arm before this one already takes this value";
          return Err(error(choice.first.start, "C247", message));
        }
      }
      if subject.ty == types::BOOLEAN {
        *truths |= 1 << u32::from(matches!(choice.first.kind, ExprKind::Boolean(true)));
      }
    }
    Ok(())
  }
}

/// The sign and the magnitude of a number, a char or a bool.
fn magnitude(value: &Expr) -> (bool, u64) {
  match value.kind {
    ExprKind::Integer { number, negative } => (negative && number != 0, number),
    ExprKind::Character(character) => (false, u64::from(u32::from(character))),
    ExprKind::Boolean(truth) => (false, u64::from(truth)),
    _ => (false, 0),
  }
}

fn real(value: &Expr) -> f64 {
  if let ExprKind::Float(real, _) = value.kind {
    return real;
  }
  let (below, number) = magnitude(value);
  if below { -(number as f64) } else { number as f64 }
}

/// Orders two values of the same type, as they are written.
pub(crate) fn order_values(a: &Expr, b: &Expr) -> Ordering {
  if let (ExprKind::Text(left), ExprKind::Text(right)) = (&a.kind, &b.kind) {
    return left.cmp(right);
  }
  if matches!(a.kind, ExprKind::Float(..)) || matches!(b.kind, ExprKind::Float(..)) {
    return real(a).partial_cmp(&real(b)).unwrap_or(Ordering::Equal);
  }
  let ((below, left), (other, right)) = (magnitude(a), magnitude(b));
  if below != other {
    return if below { Ordering::Less } else { Ordering::Greater };
  }
  let order = left.cmp(&right);
  if below { order.reverse() } else { order }
}

/// Every value of the narrow pattern is in the wide one.
pub(crate) fn covers(wide: &ValuePattern, narrow: &ValuePattern) -> bool {
  if order_values(&wide.first, &narrow.first) == Ordering::Greater {
    return false;
  }
  let end = narrow.last.as_ref().unwrap_or(&narrow.first);
  let order = order_values(end, wide.last.as_ref().unwrap_or(&wide.first));
  let open = wide.last.is_some() && !wide.inclusive;
  order == Ordering::Less
    || (order == Ordering::Equal && (!open || (narrow.last.is_some() && !narrow.inclusive)))
}
