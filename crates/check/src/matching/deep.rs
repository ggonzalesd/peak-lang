//! A match whose arms have patterns inside others: tuples, and variants with
//! values or other variants.

use crate::base::{error, internal};
use crate::matching::choices::{Step, Subject, covers};
use crate::matching::pattern::{PATTERN_REASON, check_count, reject_repeated};
use crate::matching::useful::Shape;
use crate::state::{Checker, Exits, Variant};
use crate::variables::{fixed_binding, hidden};
use peak_bytecode::program::{MAX_MEMBERS, Type, types};
use peak_ir::{Op, Place, Region, ValueCase, VariantCase};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Arm, Expr, ExprKind, Name, PartPattern, Pattern, PatternKind, ValuePattern};

/// A variable of a pattern and where its value is.
#[derive(Clone, Debug)]
pub(crate) struct Bound<'t> {
  name: &'t Name,
  from: Subject,
}

impl<'t> Checker<'t> {
  /// The first arm whose parts all fit runs. The value is on the stack.
  pub(crate) fn match_deep(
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
    let whole = Subject::new(subject, slot);
    let mut shapes: Vec<Vec<Shape<'t>>> = Vec::with_capacity(arms.len());
    let mut missing = self.missing_arm(&shapes, subject);
    let mut cases = Vec::with_capacity(arms.len());
    let mut result = types::EMPTY;
    let failures = self.problems.count;
    *exits = Exits::NONE;
    for arm in arms {
      let start = arm.pattern.start;
      if missing.is_none() {
        return Err(error(start, "C247", "Every value already has an arm"));
      }
      let saved = self.locals.len();
      let mut found = Vec::new();
      let (test, _) = self.nested(|checker| checker.arm_pattern(&whole, arm, &mut found))?;
      let shape = vec![self.shape(&arm.pattern, subject)?];
      if !self.is_useful(&shapes, &shape, &[subject]) {
        return Err(taken(start));
      }
      shapes.push(shape);
      missing = self.missing_arm(&shapes, subject);
      let value = self.attempt(|checker| {
        checker.nested(|checker| {
          checker.bind_found(&found)?;
          result = checker.arm_value(&arm.body, result, discarded, exits)?;
          Ok(())
        })
      });
      self.problems.unclear |= value.is_none();
      let (body, ()) = value.unwrap_or_default();
      self.locals.truncate(saved);
      // After the other arms, the last one always fits.
      let test = if missing.is_none() { Region::new() } else { test };
      cases.push(ValueCase { test, body });
    }
    self.stop_after(failures)?;
    if let Some(missed) = missing {
      let message = if missed.contains('.') || missed.contains("true") || missed.contains("false") {
        format!("Missing match arm '{}'", clip(&missed, 120))
      } else {
        "Add the arm '_' for the other values".to_owned()
      };
      return Err(error(node.close, "C249", message));
    }
    self.locals.truncate(outer_count);
    let ty = self.match_type(node, result, discarded)?;
    self.emit(Op::MatchValue { slot, cases }, ty, node.start);
    Ok(ty)
  }

  /// The condition of an `if let`, whose value is on the stack.
  pub(crate) fn deep_condition(&mut self, pattern: &'t Pattern, ty: Type) -> Result<Vec<Bound<'t>>> {
    reject_repeated(pattern)?;
    let slot = self.add_local(hidden(ty));
    self.emit(Op::Set(Place { slot, variable: None, shared: None }), ty, pattern.start);
    let mut found = Vec::new();
    self.test_pattern(&Subject::new(ty, slot), pattern, &mut found)?;
    Ok(found)
  }

  fn arm_pattern(&mut self, whole: &Subject, arm: &'t Arm, found: &mut Vec<Bound<'t>>) -> Result<bool> {
    reject_repeated(&arm.pattern)?;
    self.test_pattern(whole, &arm.pattern, found)
  }

  /// Leaves a bool on the stack, or returns false if every value fits.
  fn test_pattern(
    &mut self,
    subject: &Subject,
    pattern: &'t Pattern,
    found: &mut Vec<Bound<'t>>,
  ) -> Result<bool> {
    match &pattern.kind {
      PatternKind::Rest => Ok(false),
      PatternKind::Values(choices) => self.test_values(subject, choices),
      PatternKind::Tuple(parts) => self.test_tuple(subject, pattern, parts, found),
      PatternKind::Variant { .. } => self.test_pattern_variant(subject, pattern, found).map(|()| true),
    }
  }

  fn test_tuple(
    &mut self,
    subject: &Subject,
    pattern: &'t Pattern,
    parts: &'t [PartPattern],
    found: &mut Vec<Bound<'t>>,
  ) -> Result<bool> {
    let ty = subject.ty;
    if !self.is_tuple(ty) {
      return Err(self.expected_value(ty, pattern.start));
    }
    let count = self.members(ty).len();
    if parts.len() != count {
      return Err(error(pattern.start, "C297", format!("Expected a tuple with {count} values")));
    }
    let inside = |index| subject.inside(Step::Field(index as u32, self.payload_type(ty, index)));
    let subjects: Vec<Subject> = (0..count).map(inside).collect();
    self.test_parts(&subjects, parts, found)
  }

  /// Takes the payload out if the variant is the one of the pattern.
  fn test_pattern_variant(
    &mut self,
    subject: &Subject,
    pattern: &'t Pattern,
    found: &mut Vec<Bound<'t>>,
  ) -> Result<()> {
    let PatternKind::Variant { bindings, open, .. } = &pattern.kind else {
      return Err(internal("a pattern without a variant"));
    };
    let start = pattern.start;
    let (tag, variant) = self.pattern_variant(pattern, subject.ty)?;
    check_count(&variant, bindings, *open)?;
    self.read_subject(subject, start);
    let subjects = payload_parts(subject, tag, &variant);
    // A variant with a value needs a place for it, although nobody reads it.
    let slot = (variant.payload != types::EMPTY).then(|| self.add_local(hidden(variant.payload)));
    let (body, ()) = self.nested(|checker| {
      if !checker.test_parts(&subjects, bindings, found)? {
        checker.emit(Op::Boolean(true), types::BOOLEAN, start);
      }
      Ok(())
    })?;
    let (other, ()) = self.nested(|checker| {
      checker.emit(Op::Boolean(false), types::BOOLEAN, start);
      Ok(())
    })?;
    let mut cases = vec![VariantCase { tag, slot, body }];
    if self.members(subject.ty).len() > 1 {
      cases.push(VariantCase { tag: MAX_MEMBERS, slot: None, body: other });
    }
    self.emit(Op::Match(cases), types::BOOLEAN, start);
    Ok(())
  }

  /// The tag and the variant that a pattern names.
  pub(crate) fn pattern_variant(&mut self, pattern: &'t Pattern, ty: Type) -> Result<(u32, Variant)> {
    let PatternKind::Variant { qualifier, variant, .. } = &pattern.kind else {
      return Err(internal("a pattern without a variant"));
    };
    if !self.is_enum(ty) {
      return Err(self.expected_value(ty, pattern.start));
    }
    if let Some(qualifier) = qualifier
      && !self.names_type(qualifier, ty)
    {
      return Err(self.expected_value(ty, pattern.start));
    }
    let index = self.member_index(ty, variant)?;
    let found = self.members(ty).get(index).ok_or_else(|| internal("a variant that is not there"))?;
    Ok((index as u32, found.clone()))
  }

  fn expected_value(&self, ty: Type, span: Span) -> Box<peak_source::Diagnostic> {
    let name = self.type_text(ty);
    let name = clip(&name, 150);
    let message = if self.is_tuple(ty) {
      format!("Expected a pattern such as (3, name) for '{name}'")
    } else if self.is_enum(ty) {
      format!("Expected a variant of '{}'", self.definition(ty).name.as_deref().unwrap_or(name))
    } else {
      format!("Expected a value of type '{name}'")
    };
    error(span, "C246", message)
  }

  /// Leaves a bool on the stack, or returns false if every value fits.
  fn test_parts(
    &mut self,
    subjects: &[Subject],
    parts: &'t [PartPattern],
    found: &mut Vec<Bound<'t>>,
  ) -> Result<bool> {
    let mut tested = false;
    for (subject, part) in subjects.iter().zip(parts) {
      if !tested {
        tested = self.test_part(subject, part, found)?;
        continue;
      }
      let (body, more) = self.nested(|checker| checker.test_part(subject, part, found))?;
      if more {
        self.emit(Op::And(body), types::BOOLEAN, part_span(part));
      }
    }
    Ok(tested)
  }

  fn test_part(
    &mut self,
    subject: &Subject,
    part: &'t PartPattern,
    found: &mut Vec<Bound<'t>>,
  ) -> Result<bool> {
    match part {
      PartPattern::Name(name) => {
        found.push(Bound { name, from: subject.clone() });
        Ok(false)
      }
      PartPattern::Values(choices) => self.test_values(subject, choices),
      PartPattern::Nested(pattern) => self.test_pattern(subject, pattern, found),
    }
  }

  fn test_values(&mut self, part: &Subject, choices: &'t [ValuePattern]) -> Result<bool> {
    if self.is_enum(part.ty) || self.is_tuple(part.ty) {
      let span = choices.first().map_or_else(Span::default, |choice| choice.first.start);
      return Err(self.expected_value(part.ty, span));
    }
    self.test_choices(part, choices).map(|()| true)
  }

  fn test_choices(&mut self, part: &Subject, choices: &'t [ValuePattern]) -> Result<()> {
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

  /// Declares the variables of a pattern that fits.
  pub(crate) fn bind_found(&mut self, found: &[Bound<'t>]) -> Result<()> {
    for Bound { name, from } in found {
      if &*name.text == "_" {
        continue;
      }
      let mut local = fixed_binding(name, PATTERN_REASON)?;
      local.ty = from.ty;
      self.read_subject(from, name.span);
      let slot = self.add_local(local);
      self.emit(Op::Set(Place { slot, variable: None, shared: None }), from.ty, name.span);
    }
    Ok(())
  }
}

/// The values between the parentheses of a variant.
fn payload_parts(subject: &Subject, tag: u32, variant: &Variant) -> Vec<Subject> {
  if variant.payload == types::EMPTY {
    return Vec::new();
  }
  let payload = subject.inside(Step::Payload(tag, variant.payload));
  if !variant.boxed {
    return vec![payload];
  }
  let parts = variant.parts.iter().enumerate();
  parts.map(|(index, &ty)| payload.inside(Step::Field(index as u32, ty))).collect()
}

fn part_span(part: &PartPattern) -> Span {
  match part {
    PartPattern::Values(choices) => choices.first().map_or_else(Span::default, |choice| choice.first.start),
    PartPattern::Name(name) => name.span,
    PartPattern::Nested(pattern) => pattern.start,
  }
}

fn taken(span: Span) -> Box<peak_source::Diagnostic> {
  error(span, "C247", "An arm before this one already takes this value")
}
