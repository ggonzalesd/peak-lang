//! What the arms of a match leave out, and the arms that can never run.
//!
//! The arms are rows of shapes, one for each value to look at. Each step takes
//! the first value, keeps the rows that fit one way of building it, and puts
//! what is inside in its place.

use crate::base::internal;
use crate::matching::choices::covers;
use crate::state::Checker;
use peak_bytecode::program::{Type, types};
use peak_source::Result;
use peak_syntax::ast::{ExprKind, PartPattern, Pattern, PatternKind, ValuePattern};

/// A pattern without names.
#[derive(Clone, Debug)]
pub(crate) enum Shape<'t> {
  Any,
  Values(&'t [ValuePattern]),
  Tuple(Vec<Shape<'t>>),
  Variant(u32, Vec<Shape<'t>>),
}

/// A way of building the first value of the rows.
#[derive(Clone, Copy)]
enum Head<'t> {
  Tuple,
  Variant(u32),
  Value(&'t ValuePattern),
  Truth(bool),
  /// Something that no row names.
  Other,
}

type Row<'t> = Vec<Shape<'t>>;

impl Head<'_> {
  /// The row without its first value, if it fits. `inside` is how many values
  /// this one has.
  fn narrow<'t>(self, row: &[Shape<'t>], inside: usize) -> Option<Row<'t>> {
    let (first, rest) = row.split_first()?;
    let mut parts = match (self, first) {
      (_, Shape::Any) => vec![Shape::Any; inside],
      (Head::Tuple, Shape::Tuple(parts)) => parts.clone(),
      (Head::Variant(wanted), Shape::Variant(tag, parts)) if wanted == *tag => parts.clone(),
      (Head::Value(value), Shape::Values(choices)) if choices.iter().any(|wide| covers(wide, value)) => {
        Vec::new()
      }
      (Head::Truth(truth), Shape::Values(choices)) if choices.iter().any(|choice| is(choice, truth)) => {
        Vec::new()
      }
      _ => return None,
    };
    parts.extend_from_slice(rest);
    Some(parts)
  }
}

fn is(choice: &ValuePattern, truth: bool) -> bool {
  matches!(choice.first.kind, ExprKind::Boolean(value) if value == truth)
}

fn narrow_all<'t>(rows: &[Row<'t>], head: Head<'t>, inside: usize) -> Vec<Row<'t>> {
  rows.iter().filter_map(|row| head.narrow(row, inside)).collect()
}

impl<'t> Checker<'t> {
  /// The shape of a pattern that is already checked.
  pub(crate) fn shape(&mut self, pattern: &'t Pattern, ty: Type) -> Result<Shape<'t>> {
    Ok(match &pattern.kind {
      PatternKind::Rest => Shape::Any,
      PatternKind::Values(choices) => Shape::Values(choices),
      PatternKind::Tuple(parts) => {
        let inside = self.values_inside(ty, None);
        Shape::Tuple(self.part_shapes(parts, &inside)?)
      }
      PatternKind::Variant { bindings, .. } => {
        let (tag, _) = self.pattern_variant(pattern, ty)?;
        let inside = self.values_inside(ty, Some(tag));
        Shape::Variant(tag, self.part_shapes(bindings, &inside)?)
      }
    })
  }

  fn part_shapes(&mut self, parts: &'t [PartPattern], inside: &[Type]) -> Result<Vec<Shape<'t>>> {
    if parts.len() != inside.len() {
      return Err(internal("a pattern with other values"));
    }
    let shape = |(part, &ty): (&'t PartPattern, &Type)| match part {
      PartPattern::Name(_) => Ok(Shape::Any),
      PartPattern::Values(choices) => Ok(Shape::Values(choices)),
      PartPattern::Nested(pattern) => self.shape(pattern, ty),
    };
    parts.iter().zip(inside).map(shape).collect()
  }

  /// The types inside a tuple, or inside a variant of an enum.
  fn values_inside(&self, ty: Type, tag: Option<u32>) -> Vec<Type> {
    let members = self.members(ty);
    let Some(tag) = tag else {
      return (0..members.len()).map(|index| self.payload_type(ty, index)).collect();
    };
    match members.get(tag as usize) {
      Some(variant) if variant.payload == types::EMPTY => Vec::new(),
      Some(variant) if variant.boxed => variant.parts.clone(),
      Some(variant) => vec![variant.payload],
      None => Vec::new(),
    }
  }

  /// A value that no row takes, as the text of a pattern.
  pub(crate) fn missing_arm(&self, rows: &[Row<'t>], ty: Type) -> Option<String> {
    self.missing(rows, &[ty])?.pop()
  }

  fn missing(&self, rows: &[Row<'t>], columns: &[Type]) -> Option<Vec<String>> {
    let Some((&ty, rest)) = columns.split_first() else {
      return rows.is_empty().then(Vec::new);
    };
    let named = rows.iter().any(|row| !matches!(row.first(), Some(Shape::Any)));
    if named && self.is_tuple(ty) {
      return self.missing_inside(rows, Head::Tuple, &self.values_inside(ty, None), rest, "");
    }
    if named && self.is_enum(ty) {
      return (0..self.members(ty).len() as u32).find_map(|tag| {
        let name = self.members(ty).get(tag as usize).and_then(|member| member.name.as_deref());
        let name = format!(".{}", name.unwrap_or(""));
        self.missing_inside(rows, Head::Variant(tag), &self.values_inside(ty, Some(tag)), rest, &name)
      });
    }
    if named && ty == types::BOOLEAN {
      return [true, false]
        .into_iter()
        .find_map(|truth| self.missing_inside(rows, Head::Truth(truth), &[], rest, &truth.to_string()));
    }
    self.missing_inside(rows, Head::Other, &[], rest, "_")
  }

  fn missing_inside(
    &self,
    rows: &[Row<'t>],
    head: Head<'t>,
    inside: &[Type],
    rest: &[Type],
    name: &str,
  ) -> Option<Vec<String>> {
    let rows = narrow_all(rows, head, inside.len());
    let mut found = self.missing(&rows, &[inside, rest].concat())?;
    let after = found.split_off(inside.len());
    let text = if inside.is_empty() { name.to_owned() } else { format!("{name}({})", found.join(", ")) };
    Some([vec![text], after].concat())
  }

  /// Whether the last row takes something that the ones before do not.
  pub(crate) fn is_useful(&self, rows: &[Row<'t>], last: &[Shape<'t>], columns: &[Type]) -> bool {
    let (Some((first, _)), Some((&ty, rest))) = (last.split_first(), columns.split_first()) else {
      return rows.is_empty();
    };
    let fits = |head: Head<'t>, inside: &[Type]| {
      let Some(last) = head.narrow(last, inside.len()) else { return false };
      let rows = narrow_all(rows, head, inside.len());
      self.is_useful(&rows, &last, &[inside, rest].concat())
    };
    match first {
      Shape::Tuple(_) => fits(Head::Tuple, &self.values_inside(ty, None)),
      Shape::Variant(tag, _) => fits(Head::Variant(*tag), &self.values_inside(ty, Some(*tag))),
      Shape::Values(choices) => choices.iter().any(|choice| fits(Head::Value(choice), &[])),
      Shape::Any => {
        let named = rows.iter().any(|row| !matches!(row.first(), Some(Shape::Any)));
        if named && self.is_tuple(ty) {
          fits(Head::Tuple, &self.values_inside(ty, None))
        } else if named && self.is_enum(ty) {
          let mut tags = 0..self.members(ty).len() as u32;
          tags.any(|tag| fits(Head::Variant(tag), &self.values_inside(ty, Some(tag))))
        } else if named && ty == types::BOOLEAN {
          [true, false].into_iter().any(|truth| fits(Head::Truth(truth), &[]))
        } else {
          fits(Head::Other, &[])
        }
      }
    }
  }
}
