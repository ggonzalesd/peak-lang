//! Patterns and the variables that they bind.

use crate::base::{error, internal};
use crate::state::{Checker, Kind, Variant};
use crate::variables::{fixed_binding, hidden};
use peak_bytecode::program::{Type, types};
use peak_ir::{Op, Place, Slot};
use peak_source::{Result, Span};
use peak_syntax::ast::{Expr, Module, Name, PartPattern, Pattern, PatternKind};

pub(crate) const PATTERN_REASON: &str = "it comes from a pattern";

/// What `if let` tests. The caller emits the instruction with its branches.
#[derive(Clone, Debug)]
pub(crate) struct PatternTest {
  /// The type of the value.
  pub ty: Type,
  pub tag: u32,
  pub variant: Variant,
}

/// What is between the parentheses and the span where they open.
pub(crate) fn variant_parts(pattern: &Pattern) -> Result<(&[PartPattern], Span)> {
  match &pattern.kind {
    PatternKind::Variant { bindings, open, .. } => Ok((bindings, *open)),
    _ => Err(internal("a pattern without a variant")),
  }
}

/// Whether it has other patterns or values inside, and not only names.
pub(crate) fn is_deep(pattern: &Pattern) -> bool {
  let parts = match &pattern.kind {
    PatternKind::Variant { bindings, .. } => bindings,
    _ => return false,
  };
  parts.iter().any(|part| !matches!(part, PartPattern::Name(_)))
}

pub(crate) fn pattern_names(pattern: &Pattern) -> Vec<&Name> {
  let (PatternKind::Variant { bindings: parts, .. } | PatternKind::Tuple(parts)) = &pattern.kind else {
    return Vec::new();
  };
  let names = parts.iter().flat_map(|part| match part {
    PartPattern::Name(name) => vec![name],
    PartPattern::Nested(pattern) => pattern_names(pattern),
    PartPattern::Values(_) => Vec::new(),
  });
  names.filter(|name| &*name.text != "_").collect()
}

pub(crate) fn reject_repeated(pattern: &Pattern) -> Result<()> {
  let names = pattern_names(pattern);
  for (index, name) in names.iter().enumerate() {
    if names.iter().take(index).any(|other| other.text == name.text) {
      return Err(error(name.span, "C206", format!("Duplicate variable '{}'", name.text)));
    }
  }
  Ok(())
}

pub(crate) fn check_count(variant: &Variant, parts: &[PartPattern], open: Span) -> Result<()> {
  if variant.payload == types::EMPTY {
    return if parts.is_empty() { Ok(()) } else { Err(error(open, "C235", "This variant takes no value")) };
  }
  let count = variant.parts.len().max(1);
  if parts.is_empty() {
    return Err(error(open, "C100", "Expected '('"));
  }
  if parts.len() != count {
    let name = variant.name.as_deref().unwrap_or("");
    return Err(error(open, "C290", format!("Variant '{name}' has {count} values")));
  }
  Ok(())
}

impl<'t> Checker<'t> {
  /// The slot of the payload. Values stored in a record go through a hidden
  /// variable that `unpack_payload` reads inside the selected branch.
  pub(crate) fn bind_payload(&mut self, pattern: &'t Pattern, variant: &Variant) -> Result<Slot> {
    let (parts, open) = variant_parts(pattern)?;
    check_count(variant, parts, open)?;
    reject_repeated(pattern)?;
    let Some(PartPattern::Name(first)) = parts.first() else {
      return Err(internal("a pattern inside a simple one"));
    };
    let mut local = if variant.boxed { hidden(types::EMPTY) } else { fixed_binding(first, PATTERN_REASON)? };
    local.ty = variant.payload;
    Ok(self.add_local(local))
  }

  pub(crate) fn unpack_payload(&mut self, pattern: &'t Pattern, variant: &Variant, slot: Slot) -> Result<()> {
    if !variant.boxed {
      return Ok(());
    }
    let (parts, _) = variant_parts(pattern)?;
    for (index, (&ty, part)) in variant.parts.iter().zip(parts).enumerate() {
      let PartPattern::Name(name) = part else { continue };
      let mut local = fixed_binding(name, PATTERN_REASON)?;
      local.ty = ty;
      let place = Place { slot, variable: None, shared: None };
      self.emit(Op::Get { place, unopened: false }, variant.payload, name.span);
      self.emit(Op::Field(index as u32), ty, name.span);
      let slot = self.add_local(local);
      self.emit(Op::Set(Place { slot, variable: None, shared: None }), ty, name.span);
    }
    Ok(())
  }

  /// Whether the name before the dot of a pattern is the one of the type.
  pub(crate) fn names_type(&self, name: &Name, ty: Type) -> bool {
    self.note_type(name);
    let definition = self.definition(ty);
    if let Some(generic) = definition.generic {
      return self.find_generic(&name.text) == Some(generic);
    }
    let found = definition.name.as_deref().unwrap_or("");
    if let Some(import) = self.find_import(&name.text) {
      return import.module == definition.module && &*import.name == found;
    }
    let visible = definition.module == self.module
      || definition.module == Module::Builtin
      || definition.kind != Kind::Enum;
    visible && &*name.text == found
  }

  pub(crate) fn pattern_test(&mut self, pattern: &'t Pattern, subject: &'t Expr) -> Result<PatternTest> {
    let PatternKind::Variant { qualifier, variant, bindings, open } = &pattern.kind else {
      return Err(internal("if let without a variant"));
    };
    let mut wanted = types::EMPTY;
    let mut family = None;
    let mut generic = None;
    let tag = if let Some(name) = qualifier {
      generic = self.find_generic(&name.text);
      self.note_type(name);
      wanted = match generic {
        Some(id) => self.generics[id].this.unwrap_or(types::EMPTY),
        None => self.named_type(name)?,
      };
      if wanted < types::FIRST_ENUM {
        return Err(error(name.span, "C215", "Expected an enum variant"));
      }
      if !self.is_enum(wanted) {
        return Err(error(name.span, "C245", "Expected an enum"));
      }
      self.member_index(wanted, variant)?
    } else {
      let option = matches!(&*variant.text, "Some" | "None");
      if !option && !matches!(&*variant.text, "Ok" | "Err") {
        return Err(error(variant.span, "C215", "Expected an enum variant"));
      }
      family = Some(if option { Kind::Option } else { Kind::Result });
      usize::from(matches!(&*variant.text, "None" | "Err"))
    };
    let actual = self.expression(subject)?;
    match family {
      Some(kind) => {
        if self.kind(actual) != Some(kind) {
          let name = if kind == Kind::Option { "Option" } else { "Result" };
          return Err(error(
            subject.whole(),
            "C215",
            format!("Expected {name}, found {}", self.short_type(actual)),
          ));
        }
      }
      None => {
        let other = match generic {
          Some(id) => !self.is_enum(actual) || self.definition(actual).generic != Some(id),
          None => self.layout(actual) != wanted,
        };
        if other {
          let name = self.definition(wanted).name.as_deref().unwrap_or("");
          return Err(error(
            subject.whole(),
            "C237",
            format!("Pattern expects '{name}', found {}", self.short_type(actual)),
          ));
        }
      }
    }
    let found = self.members(actual).get(tag).ok_or_else(|| internal("a variant that is not there"))?;
    let found = found.clone();
    if found.payload == types::EMPTY && !bindings.is_empty() {
      return Err(error(*open, "C235", "This variant takes no value"));
    }
    Ok(PatternTest { ty: actual, tag: tag as u32, variant: found })
  }
}
