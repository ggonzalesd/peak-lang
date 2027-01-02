//! How deep types can nest.

use peak_bytecode::program::{MAX_TAGS, Type, types};
use peak_source::{Result, Span};
use peak_syntax::ast::{ItemKind, Module};

use crate::base::error;
use crate::state::{Checker, Kind};

/// Types inside types in the version of a generic one.
const MAX_NESTING: u32 = 32;

impl<'t> Checker<'t> {
  /// Tags that a value needs, or zero if it cannot be represented on its own.
  ///
  /// Every enum inside an enum needs a tag. A record starts again from zero, so
  /// this boxes the values of an enum that contains itself or nests too far.
  pub(crate) fn enum_depth(&mut self, ty: Type) -> u32 {
    let ty = self.layout(ty);
    let owner = self.definition(ty);
    if let Some(depth) = owner.depth {
      return depth;
    }
    if owner.visiting {
      return 0;
    }
    let (kind, count) = (owner.kind, owner.members.len());
    self.definition_mut(ty).visiting = true;
    let mut depth = 1;
    for index in 0..count {
      let payload = self.definition(ty).members[index].payload;
      if !self.is_enum(payload) {
        continue;
      }
      let inner = self.enum_depth(payload);
      if inner == 0 || inner == MAX_TAGS {
        if kind != Kind::Enum {
          self.definition_mut(ty).visiting = false;
          return 0;
        }
        let parts = self.definition(ty).members[index].parts.clone();
        let boxed = self.tuple_type(&parts[..1]);
        let variant = &mut self.definition_mut(ty).members[index];
        variant.boxed = true;
        variant.payload = boxed;
      } else if inner >= depth {
        depth = inner + 1;
      }
    }
    let owner = self.definition_mut(ty);
    owner.visiting = false;
    owner.depth = Some(depth);
    depth
  }

  pub(crate) fn check_nesting(&self, name: &str, arguments: &[Type], span: Span) -> Result<()> {
    if arguments.iter().any(|&argument| self.nesting(argument) > MAX_NESTING) {
      return Err(error(span, "C319", format!("'{name}' needs endless versions of itself")));
    }
    Ok(())
  }

  /// A type needs at least one finite value.
  pub(crate) fn check_finite_types(&mut self) -> Result<()> {
    let finite = self.finite_types();
    let tree = self.tree;
    for (module, script) in tree.scripts.iter().enumerate() {
      self.module = Module::File(module as u32);
      for item in &script.items {
        let ItemKind::Type(definition) = &item.kind else { continue };
        let this = self.declared_type(definition)?;
        if !finite[(this - types::FIRST_ENUM) as usize] {
          let name = &definition.name.text;
          let message = format!("Type '{name}' always contains another '{name}'. Use Option to end it");
          return Err(error(definition.name.span, "C287", message));
        }
      }
    }
    self.module = Module::File(tree.scripts.len() as u32);
    Ok(())
  }

  /// By type, repeating until nothing changes.
  fn finite_types(&self) -> Vec<bool> {
    let mut finite = vec![false; self.types.len()];
    let mut changed = true;
    while changed {
      changed = false;
      for index in 0..finite.len() {
        if finite[index] {
          continue;
        }
        let ty = types::FIRST_ENUM + index as Type;
        let known = |member: Type| {
          member < types::FIRST_ENUM || finite[(self.layout(member) - types::FIRST_ENUM) as usize]
        };
        let mut members = self.members(ty).iter().map(|member| known(member.payload));
        let found = match self.definition(ty).kind {
          Kind::List | Kind::Function | Kind::Task | Kind::Parameter | Kind::Spread => true,
          Kind::Record | Kind::Array { .. } => members.all(|member| member),
          _ => members.any(|member| member),
        };
        finite[index] = found;
        changed |= found;
      }
    }
    finite
  }
}
