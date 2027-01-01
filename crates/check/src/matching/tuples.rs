//! A match on the values of a tuple.

use crate::base::{error, internal};
use crate::matching::choices::{Subject, covers};
use crate::matching::pattern::PATTERN_REASON;
use crate::state::{Checker, Exits};
use crate::variables::{fixed_binding, hidden};
use peak_bytecode::program::{Type, types};
use peak_ir::{Op, Place, ValueCase};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Arm, Expr, ExprKind, PartPattern, PatternKind};

impl<'t> Checker<'t> {
  /// The first arm whose parts all fit runs. The tuple is on the stack.
  pub(crate) fn match_tuple(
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
    let parts: Vec<Subject> = (0..self.members(subject).len())
      .map(|index| Subject {
        ty: self.payload_type(subject, index),
        slot,
        part: Some((subject, index as u32)),
      })
      .collect();
    let mut cases = Vec::with_capacity(arms.len());
    let mut result = types::EMPTY;
    let mut complete = false;
    let failures = self.problems.count;
    *exits = Exits::NONE;
    for (index, arm) in arms.iter().enumerate() {
      if complete {
        return Err(error(arm.pattern.start, "C247", "Every value already has an arm"));
      }
      let patterns = self.part_patterns(subject, arm, &parts)?;
      reject_covered(arms, index)?;
      complete = patterns.iter().all(|pattern| matches!(pattern, PartPattern::Name(_)));
      let (test, ()) = self.nested(|checker| checker.test_parts(&parts, patterns))?;
      let saved = self.locals.len();
      let value = self.attempt(|checker| {
        checker.nested(|checker| {
          checker.bind_parts(&parts, patterns)?;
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
    if !complete {
      return Err(error(node.close, "C249", "Add the arm '_' for the other values"));
    }
    self.locals.truncate(outer_count);
    let ty = self.match_type(node, result, discarded)?;
    self.emit(Op::MatchValue { slot, cases }, ty, node.start);
    Ok(ty)
  }

  /// The patterns of an arm, which are none for `_`.
  fn part_patterns(&self, subject: Type, arm: &'t Arm, parts: &[Subject]) -> Result<&'t [PartPattern]> {
    let patterns = match &arm.pattern.kind {
      PatternKind::Rest => return Ok(&[]),
      PatternKind::Tuple(patterns) => patterns,
      PatternKind::Values(_) | PatternKind::Variant { .. } => {
        let name = self.type_text(subject);
        let message = format!("Expected a pattern such as (3, name) for '{}'", clip(&name, 150));
        return Err(error(arm.pattern.start, "C246", message));
      }
    };
    if patterns.len() != parts.len() {
      let message = format!("Expected a tuple with {} values", parts.len());
      return Err(error(arm.pattern.start, "C297", message));
    }
    Ok(patterns)
  }

  /// Nothing if the arm takes every value.
  fn test_parts(&mut self, parts: &[Subject], patterns: &'t [PartPattern]) -> Result<()> {
    let mut first = true;
    for (part, pattern) in parts.iter().zip(patterns) {
      let PartPattern::Values(choices) = pattern else {
        continue;
      };
      if std::mem::take(&mut first) {
        self.test_choices(*part, choices)?;
        continue;
      }
      let (body, ()) = self.nested(|checker| checker.test_choices(*part, choices))?;
      let span = choices.first().map_or_else(Span::default, |choice| choice.first.start);
      self.emit(Op::And(body), types::BOOLEAN, span);
    }
    Ok(())
  }

  fn test_choices(&mut self, part: Subject, choices: &'t [peak_syntax::ast::ValuePattern]) -> Result<()> {
    for (position, choice) in choices.iter().enumerate() {
      if position == 0 {
        self.test_choice(part, choice)?;
        continue;
      }
      let (body, ()) = self.nested(|checker| checker.test_choice(part, choice))?;
      self.emit(Op::Or(body), types::BOOLEAN, choice.first.start);
      if choices.iter().take(position).any(|wide| covers(wide, choice)) {
        return Err(taken(choice.first.start));
      }
    }
    Ok(())
  }

  fn bind_parts(&mut self, parts: &[Subject], patterns: &'t [PartPattern]) -> Result<()> {
    for (index, (part, pattern)) in parts.iter().zip(patterns).enumerate() {
      let PartPattern::Name(name) = pattern else {
        continue;
      };
      if &*name.text == "_" {
        continue;
      }
      let same = |other: &PartPattern| matches!(other, PartPattern::Name(other) if other.text == name.text);
      if patterns.iter().take(index).any(same) {
        return Err(error(name.span, "C206", format!("Duplicate variable '{}'", name.text)));
      }
      let mut local = fixed_binding(name, PATTERN_REASON)?;
      local.ty = part.ty;
      self.read_subject(*part, name.span);
      let slot = self.add_local(local);
      self.emit(Op::Set(Place { slot, variable: None, shared: None }), part.ty, name.span);
    }
    Ok(())
  }
}

fn taken(span: Span) -> Box<peak_source::Diagnostic> {
  error(span, "C247", "An arm before this one already takes this value")
}

/// An arm that can never run, because one before it takes all its values.
fn reject_covered(arms: &[Arm], index: usize) -> Result<()> {
  let Some(arm) = arms.get(index) else { return Ok(()) };
  let PatternKind::Tuple(narrow) = &arm.pattern.kind else {
    return Ok(());
  };
  let covered = arms.iter().take(index).any(|earlier| match &earlier.pattern.kind {
    PatternKind::Tuple(wide) => wide.iter().zip(narrow).all(|(wide, narrow)| covers_part(wide, narrow)),
    _ => false,
  });
  if covered { Err(taken(arm.pattern.start)) } else { Ok(()) }
}

fn covers_part(wide: &PartPattern, narrow: &PartPattern) -> bool {
  match (wide, narrow) {
    (PartPattern::Name(_), _) => true,
    (PartPattern::Values(_), PartPattern::Name(_)) => false,
    (PartPattern::Values(wide), PartPattern::Values(narrow)) => {
      narrow.iter().all(|narrow| wide.iter().any(|wide| covers(wide, narrow)))
    }
  }
}
