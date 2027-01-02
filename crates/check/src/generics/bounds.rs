//! Checks that type arguments implement what their parameters ask for.

use peak_bytecode::program::{Type, types};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{ItemKind, Module};

use crate::base::{error, internal};
use crate::state::{Bound, BoundCheck, Checker, InterfaceId, Kind, Scope};

/// A limit can leave an argument open with `EMPTY`.
pub(crate) fn same_types(actual: &[Type], wanted: &[Type]) -> bool {
  wanted.iter().enumerate().all(|(index, &ty)| ty == types::EMPTY || actual.get(index) == Some(&ty))
}

impl<'t> Checker<'t> {
  /// The first limit that the arguments do not meet, and its parameter.
  pub(crate) fn unmet_bound(
    &mut self,
    wanted: &Scope,
    arguments: &[Type],
    first: usize,
    span: Span,
  ) -> Result<Option<(usize, Bound)>> {
    for (index, entry) in wanted.iter().enumerate().skip(first) {
      let mut next = 0;
      while next < self.bound_lists[entry.bounds].len() {
        let bound = self.bound_lists[entry.bounds][next].clone();
        next += 1;
        let mut expected = Vec::with_capacity(bound.arguments.len());
        for &argument in &bound.arguments {
          expected.push(self.replace(wanted, arguments, argument, span)?);
        }
        let ty = *arguments.get(index).ok_or_else(|| internal("too few type arguments"))?;
        let mut position = 0;
        let mut met = false;
        while !met && let Some(actual) = self.next_implementation(ty, bound.interface, true, &mut position)? {
          met = same_types(&actual.arguments, &expected);
        }
        if !met {
          return Ok(Some((index, Bound { interface: bound.interface, arguments: expected })));
        }
      }
    }
    Ok(None)
  }

  /// How to get an interface that `@derive` can write, for a type of the program.
  pub(crate) fn derive_hint(&self, ty: Type, interface: InterfaceId) -> String {
    let script_of = |module| match module {
      Module::Builtin => None,
      Module::File(file) => self.tree.scripts.get(file as usize),
    };
    let name = self.interface_name(interface);
    let items = script_of(self.interfaces[interface].module).into_iter().flat_map(|script| &script.items);
    let has_recipe =
      { items }.any(|item| matches!(&item.kind, ItemKind::Derive { interface } if *interface.text == *name));
    if !has_recipe
      || !(self.is_struct(ty) || self.is_enum(ty))
      || self.definition(ty).name.is_none()
      || script_of(self.definition(ty).module).is_some_and(|script| script.library.is_some())
      || self.family(ty).is_some()
    {
      return String::new();
    }
    match name {
      "ToResponse" => ". Write @derive(Encode, ToResponse) before it, or its impl".to_owned(),
      _ => format!(". Write @derive({name}) before it"),
    }
  }

  /// Always fails.
  pub(crate) fn reject_hash(&mut self, ty: Type, span: Span) -> Result<()> {
    let problem = match self.has_kind(ty, Kind::Parameter) {
      true => None,
      false => self.hash_problem(ty)?,
    };
    let message = format!(
      "'{}' does not implement 'Hash'{}{}",
      clip(&self.type_text(ty), 80),
      if problem.is_some() { ". " } else { "" },
      problem.unwrap_or_default()
    );
    Err(error(span, "C321", message))
  }

  pub(crate) fn require_bounds(
    &mut self,
    wanted: &Scope,
    arguments: &[Type],
    first: usize,
    span: Span,
  ) -> Result<()> {
    // The checks on a generic function or type already cover its versions.
    let version = self.declared_function().is_some_and(|function| function.origin.is_some());
    if self.instantiating != 0 || version {
      return Ok(());
    }
    if !self.impls_ready {
      let check = BoundCheck {
        wanted: wanted.clone(),
        arguments: arguments.to_vec(),
        first,
        scope: self.scope.clone(),
        span,
      };
      self.bound_checks.push(check);
      return Ok(());
    }
    for (entry, &ty) in wanted.iter().zip(arguments).skip(first) {
      if entry.is_readonly {
        self.reject_changeable(ty, span)?;
        self.require_freezable(ty, span)?;
      }
    }
    let Some((index, missing)) = self.unmet_bound(wanted, arguments, first, span)? else { return Ok(()) };
    let ty = *arguments.get(index).ok_or_else(|| internal("too few type arguments"))?;
    if self.is_standard(missing.interface, "Hash") {
      self.reject_hash(ty, span)?;
    }
    let message = format!(
      "'{}' does not implement '{}'{}",
      clip(&self.type_text(ty), 100),
      clip(&self.bound_text(missing.interface, &missing.arguments), 80),
      self.derive_hint(ty, missing.interface)
    );
    Err(error(span, "C321", message))
  }
}
