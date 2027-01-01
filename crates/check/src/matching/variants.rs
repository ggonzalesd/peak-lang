//! A match on the variants of an enum.

use crate::base::{error, internal};
use crate::matching::pattern::is_deep;
use crate::state::{Checker, Exits};
use peak_bytecode::number;
use peak_bytecode::program::{MAX_MEMBERS, Type, types};
use peak_ir::{Op, VariantCase};
use peak_source::Result;
use peak_syntax::ast::{Arm, Body, Expr, ExprKind, PatternKind};

impl<'t> Checker<'t> {
  /// The common type of this arm and the ones before.
  pub(crate) fn arm_value(
    &mut self,
    body: &'t Body,
    result: Type,
    discarded: bool,
    exits: &mut Exits,
  ) -> Result<Type> {
    let expected = if result != types::EMPTY { result } else { self.expected };
    let mut arm = Exits::NONE;
    let value = self.body_value(body.into(), expected, discarded, &mut arm)?;
    *exits = exits.or(arm);
    if value != types::EMPTY && result != types::EMPTY && result != value {
      let span = body.value.as_ref().map_or(body.start, |value| value.whole());
      return Err(self.mismatch(span, "C248", "The arms before this one give", result, value));
    }
    Ok(if value != types::EMPTY { value } else { result })
  }

  /// `EMPTY` if nobody uses the value.
  pub(crate) fn match_type(&self, node: &'t Expr, result: Type, discarded: bool) -> Result<Type> {
    if discarded {
      return Ok(types::EMPTY);
    }
    let result = if result == types::EMPTY { self.expected } else { result };
    if result == types::EMPTY {
      return Err(error(node.start, "C250", "Cannot infer the type of a match without values"));
    }
    Ok(result)
  }

  pub(crate) fn match_expression(
    &mut self,
    node: &'t Expr,
    discarded: bool,
    exits: &mut Exits,
  ) -> Result<Type> {
    let ExprKind::Match { value, arms } = &node.kind else {
      return Err(internal("not a match"));
    };
    let subject = self.expected_expression(value, types::EMPTY)?;
    if number::is_number(subject) || matches!(subject, types::CHAR | types::TEXT | types::BOOLEAN) {
      return self.match_choices(subject, node, discarded, exits);
    }
    if self.is_tuple(subject) {
      return self.match_deep(subject, node, discarded, exits);
    }
    if !self.is_enum(subject) {
      let message = "Match expects an enum, a number, a bool, a char, a string or a tuple of them";
      return Err(error(value.whole(), "C245", message));
    }
    if arms.iter().any(|arm| is_deep(&arm.pattern)) {
      return self.match_deep(subject, node, discarded, exits);
    }
    let count = self.members(subject).len();
    let mut seen = vec![false; count];
    let mut cases = Vec::with_capacity(count);
    let mut result = types::EMPTY;
    *exits = Exits::NONE;
    let failures = self.problems.count;
    for arm in arms {
      let done = cases.len();
      let case = self
        .attempt(|checker| checker.variant_arm(subject, arm, &mut seen, done, &mut result, discarded, exits));
      self.problems.unclear |= case.is_none();
      cases.extend(case);
    }
    // The arms that failed can be the ones that are missing.
    self.stop_after(failures)?;
    if let Some(missed) = seen.iter().position(|seen| !seen) {
      let name = self.members(subject).get(missed).and_then(|member| member.name.as_deref());
      let message = format!("Missing match arm '{}'", name.unwrap_or(""));
      return Err(error(node.close, "C249", message));
    }
    let ty = self.match_type(node, result, discarded)?;
    self.emit(Op::Match(cases), ty, node.start);
    Ok(ty)
  }

  #[expect(clippy::too_many_arguments, reason = "the state of the match that the arms share")]
  fn variant_arm(
    &mut self,
    subject: Type,
    arm: &'t Arm,
    seen: &mut [bool],
    done: usize,
    result: &mut Type,
    discarded: bool,
    exits: &mut Exits,
  ) -> Result<VariantCase> {
    let pattern = &arm.pattern;
    let start = pattern.start;
    let rest = matches!(pattern.kind, PatternKind::Rest);
    if rest && done == seen.len() {
      return Err(error(start, "C247", "Every variant already has an arm"));
    }
    let name = self.definition(subject).name.clone();
    let name = name.as_deref().unwrap_or("");
    let expected = || error(start, "C246", format!("Expected a variant of '{name}'"));
    let mut tag = MAX_MEMBERS;
    let mut variant = None;
    match &pattern.kind {
      PatternKind::Values(_) | PatternKind::Tuple(_) => return Err(expected()),
      PatternKind::Rest => seen.fill(true),
      PatternKind::Variant { qualifier, variant: wanted, .. } => {
        if let Some(qualifier) = qualifier
          && !self.names_type(qualifier, subject)
        {
          return Err(expected());
        }
        let index = self.member_index(subject, wanted)?;
        let found =
          self.members(subject).get(index).ok_or_else(|| internal("a variant that is not there"))?;
        let found = found.clone();
        let visited = seen.get_mut(index).ok_or_else(|| internal("a variant that is not there"))?;
        if *visited {
          let text = found.name.as_deref().unwrap_or("");
          return Err(error(start, "C247", format!("Duplicate match arm '{text}'")));
        }
        *visited = true;
        tag = index as u32;
        variant = Some(found);
      }
    }
    let saved = self.locals.len();
    let mut slot = None;
    let payload = variant.as_ref().filter(|variant| variant.payload != types::EMPTY);
    if let Some(variant) = payload {
      slot = Some(self.bind_payload(pattern, variant)?);
    } else if let PatternKind::Variant { bindings, open, .. } = &pattern.kind
      && !bindings.is_empty()
    {
      return Err(error(*open, "C235", "This variant takes no value"));
    }
    let (body, ()) = self.nested(|checker| {
      if let (Some(variant), Some(slot)) = (payload, slot) {
        checker.unpack_payload(pattern, variant, slot)?;
      }
      *result = checker.arm_value(&arm.body, *result, discarded, exits)?;
      Ok(())
    })?;
    self.locals.truncate(saved);
    Ok(VariantCase { tag, slot, body })
  }

  pub(crate) fn match_value(&mut self, node: &'t Expr, discarded: bool, exits: &mut Exits) -> Result<Type> {
    let outer = self.move_floor;
    self.move_floor = self.locals.len();
    let result = self.match_expression(node, discarded, exits)?;
    self.move_floor = outer;
    self.origin = 0;
    Ok(result)
  }
}
