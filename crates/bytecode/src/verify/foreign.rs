//! The calls of functions of C.

use super::TypeKind;
use super::region::{Check, Region, Verifier};
use crate::program::{Type, types};

/// How a value goes to C and comes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
  /// An integer or a float of this type.
  Number(Type),
  Bool,
  /// An optional one can be null.
  Text {
    optional: bool,
  },
  /// A record with only an address.
  Pointer {
    optional: bool,
  },
  /// A list of `u8`, which C can write.
  Bytes,
}

#[derive(Clone, Debug)]
pub struct Foreign {
  pub library: String,
  pub symbol: String,
  /// `None` is an `out`.
  pub parameters: Vec<Option<Shape>>,
  /// What C returns, if it does, and then each `out`.
  pub results: Vec<Shape>,
  pub returns: bool,
  /// It works in another thread, and the event loop goes on.
  pub waits: bool,
  /// Several calls can work at once. If not, the ones of its library go in order.
  pub parallel: bool,
  /// A bit for each parameter with a pointer that only one call can use.
  pub held: u32,
  /// Where the next instruction starts.
  pub end: usize,
}

impl Verifier<'_> {
  fn text(&self, region: &mut Region) -> Check<String> {
    let invalid = "Invalid name of C";
    let size = self.size(&mut region.pc, region.end, invalid)?;
    let end = region.pc + size;
    let text = self.code.get(region.pc..end).and_then(|text| std::str::from_utf8(text).ok());
    region.pc = end;
    text.map(str::to_owned).ok_or(invalid)
  }

  fn shape(&self, ty: Type) -> Option<Shape> {
    let optional = self.kind(ty) == Some(TypeKind::Option);
    let inner = if optional { self.member(ty, 0)? } else { ty };
    let pointer = self.kind(inner) == Some(TypeKind::Record)
      && self.member(inner, 0) == Some(types::U64)
      && self.member(inner, 1).is_none();
    match inner {
      types::TEXT => Some(Shape::Text { optional }),
      _ if pointer => Some(Shape::Pointer { optional }),
      _ if optional => None,
      types::BOOLEAN => Some(Shape::Bool),
      types::INTEGER | types::I8..=types::F64 => Some(Shape::Number(inner)),
      _ => None,
    }
  }

  /// The types of what C leaves, which a tuple has if there are several.
  fn results(&self, given: Type, count: usize, invalid: &'static str) -> Check<Vec<Shape>> {
    if count == 0 {
      return if given == types::VOID { Ok(Vec::new()) } else { Err(invalid) };
    }
    if count == 1 {
      return Ok(vec![self.shape(given).ok_or(invalid)?]);
    }
    let member = |index| self.member(given, index);
    if self.kind(given) != Some(TypeKind::Record) || member(count).is_some() {
      return Err(invalid);
    }
    let shapes = (0..count).map(|index| self.shape(member(index)?));
    shapes.collect::<Option<_>>().ok_or(invalid)
  }

  pub(super) fn foreign(&mut self, region: &mut Region) -> Check {
    let invalid = "Invalid call of C";
    let start = self.offset;
    let (library, symbol) = (self.text(region)?, self.text(region)?);
    let count = self.size(&mut region.pc, region.end, invalid)?;
    let mut taken = Vec::new();
    let mut parameters = Vec::with_capacity(count);
    for _ in 0..count {
      let ty = self.operand(region, invalid)?;
      if ty == types::EMPTY {
        parameters.push(None);
        continue;
      }
      let bytes = self.kind(ty) == Some(TypeKind::List) && self.member(ty, 0) == Some(types::U8);
      let shape = if bytes { Some(Shape::Bytes) } else { self.shape(ty) };
      parameters.push(Some(shape.ok_or(invalid)?));
      taken.push(ty);
    }
    let flags = self.operand(region, invalid)?;
    let (returns, waits, parallel) = (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0);
    let held = self.operand(region, invalid)?;
    let given = self.operand(region, invalid)?;
    for &ty in taken.iter().rev() {
      self.expect(region, ty, invalid)?;
    }
    let outs = count - taken.len();
    let results = self.results(given, outs + usize::from(returns), invalid)?;
    self.push(given);
    let foreign =
      Foreign { library, symbol, parameters, results, returns, waits, parallel, held, end: region.pc };
    self.foreigns.insert(start, foreign);
    Ok(())
  }
}
