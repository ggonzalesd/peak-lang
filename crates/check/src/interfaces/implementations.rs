//! Which types implement which interfaces.

use std::collections::HashSet;

use peak_bytecode::list::{ElementRule, valid_element};
use peak_bytecode::number::{is_number, is_unsigned};
use peak_bytecode::program::{Type, types};
use peak_source::{Result, Span, clip};

use crate::base::internal;
use crate::state::{Checker, ImplId, InterfaceId, Kind};

/// One of the ways in which a type implements an interface.
#[derive(Clone, Debug)]
pub(crate) struct Found {
  /// Absent in a type parameter or a basic type.
  pub implementation: Option<ImplId>,
  /// One for each argument of the interface.
  pub arguments: Vec<Type>,
  /// One for each parameter of the impl.
  pub known: Vec<Type>,
}

impl<'t> Checker<'t> {
  /// Visits the implementations from a position that starts at zero. `limited`
  /// also requires the bounds of a generic impl. From one, it skips the
  /// operators that the type has in the language.
  pub(crate) fn next_implementation(
    &mut self,
    ty: Type,
    interface: InterfaceId,
    limited: bool,
    position: &mut usize,
  ) -> Result<Option<Found>> {
    let ty = self.method_owner(ty);
    let count = self.interfaces[interface].scope.len() - 1;
    if self.has_kind(ty, Kind::Parameter) {
      return Ok(self.next_bound(ty, interface, count, position));
    }
    if *position == 0 {
      *position += 1;
      if let Some(mut arguments) = self.builtin_arguments(ty, interface)? {
        arguments.truncate(count);
        return Ok(Some(Found { implementation: None, arguments, known: Vec::new() }));
      }
    }
    while *position <= self.implementations.len() {
      let index = *position - 1;
      *position += 1;
      let found = &self.implementations[index];
      if found.interface != Some(interface) {
        continue;
      }
      let Some(own) = self.match_impl(index, ty) else { continue };
      let scope = found.scope.clone();
      let mut arguments = found.arguments.clone();
      arguments.truncate(count);
      if limited && !own.is_empty() && self.unmet_bound(&scope, &own, 0, Span::default())?.is_some() {
        continue;
      }
      if !own.is_empty() {
        for argument in &mut arguments {
          *argument = self.replace(&scope, &own, *argument, Span::default())?;
        }
      }
      return Ok(Some(Found { implementation: Some(index), arguments, known: own }));
    }
    Ok(None)
  }

  fn next_bound(
    &self,
    ty: Type,
    interface: InterfaceId,
    count: usize,
    position: &mut usize,
  ) -> Option<Found> {
    let list = &self.bound_lists[self.parameter_bounds(self.layout(ty))?];
    let readonly = self.is_readonly(ty);
    while let Some(bound) = list.get(*position) {
      *position += 1;
      if bound.interface == interface && (!readonly || self.keeps_this(interface)) {
        let arguments = bound.arguments.iter().take(count).copied().collect();
        return Some(Found { implementation: None, arguments, known: Vec::new() });
      }
    }
    None
  }

  /// The arguments of the interface, or None if the type does not implement it.
  pub(crate) fn find_implementation(
    &mut self,
    ty: Type,
    interface: InterfaceId,
    limited: bool,
  ) -> Result<Option<Vec<Type>>> {
    let mut position = 0;
    let found = self.next_implementation(ty, interface, limited, &mut position)?;
    Ok(found.map(|found| found.arguments))
  }

  /// An impl that a program wrote, or a limit of a parameter.
  pub(crate) fn written_implementation(&mut self, ty: Type, name: &str) -> Result<Option<Vec<Type>>> {
    let interface = self.interface_in(self.prelude(), name);
    let interface = interface.ok_or_else(|| internal("a standard interface is missing"))?;
    let mut position = usize::from(!self.has_kind(ty, Kind::Parameter));
    let found = self.next_implementation(ty, interface, true, &mut position)?;
    Ok(found.map(|found| found.arguments))
  }

  /// Compares every part, unless the type has its own `Equal`. Functions, method
  /// references, tasks and type parameters without `Equal` cannot be compared.
  pub(crate) fn is_comparable(&mut self, ty: Type) -> Result<bool> {
    let ty = self.method_owner(ty);
    if ty <= types::VOID {
      return Ok(ty != types::EMPTY);
    }
    if self.written_implementation(ty, "Equal")?.is_some() {
      self.custom_equal = true;
      return Ok(true);
    }
    let source = self.definition(ty);
    if matches!(source.kind, Kind::Method { .. } | Kind::Function | Kind::Task | Kind::Parameter) {
      return Ok(false);
    }
    if source.visiting {
      return Ok(true);
    }
    let count = self.members(ty).len();
    self.definition_mut(ty).visiting = true;
    let mut result = true;
    for index in 0..count {
      if !result {
        break;
      }
      let payload = self.payload_type(ty, index);
      result = payload == types::EMPTY || self.is_comparable(payload)?;
    }
    self.definition_mut(ty).visiting = false;
    Ok(result)
  }

  /// What prevents a type from having a hash. The hash of a key must not
  /// change, and equal keys must have the same one.
  pub(crate) fn hash_problem(&mut self, ty: Type) -> Result<Option<String>> {
    let ty = self.method_owner(ty);
    let without = || Ok(Some("This type has no hash".to_string()));
    if ty <= types::VOID {
      return if ty == types::EMPTY { without() } else { Ok(None) };
    }
    if self.written_implementation(ty, "Hash")?.is_some() {
      return Ok(None);
    }
    if self.is_list(ty) && !self.is_readonly(ty) {
      return Ok(Some("The hash of a list would change with its elements".into()));
    }
    if matches!(self.definition(ty).kind, Kind::Method { .. } | Kind::Function | Kind::Task | Kind::Parameter)
    {
      return without();
    }
    if self.written_implementation(ty, "Equal")?.is_some() {
      let text = self.type_text(ty);
      let problem = format!("'{}' has its own Equal, so it also needs its own Hash", clip(&text, 100));
      return Ok(Some(problem));
    }
    if self.definition(ty).visiting {
      return Ok(None);
    }
    self.definition_mut(ty).visiting = true;
    let result = self.member_hash_problem(ty)?;
    self.definition_mut(ty).visiting = false;
    Ok(result)
  }

  fn member_hash_problem(&mut self, ty: Type) -> Result<Option<String>> {
    for index in 0..self.members(ty).len() {
      let record = self.is_struct(ty) && !self.is_tuple(ty);
      let member = &self.members(ty)[index];
      if record && !member.readonly && !self.is_readonly(ty) {
        let name = member.name.as_deref().unwrap_or("");
        let text = self.type_text(ty);
        let problem = format!(
          "Field '{}' of '{}' must be readonly, because the hash cannot change",
          clip(name, 60),
          clip(&text, 80)
        );
        return Ok(Some(clip(&problem, 255).to_string()));
      }
      let payload = member.payload;
      if payload != types::EMPTY {
        let problem = self.hash_problem(payload)?;
        if problem.is_some() {
          return Ok(problem);
        }
      }
    }
    Ok(None)
  }

  /// The operators that the language already gives to a type.
  pub(crate) fn builtin_arguments(&mut self, ty: Type, interface: InterfaceId) -> Result<Option<Vec<Type>>> {
    if self.interfaces[interface].module != self.prelude() {
      return Ok(None);
    }
    let same = || Some(vec![ty, ty]);
    let when = |condition: bool| condition.then(Vec::new);
    Ok(match self.interface_name(interface) {
      "Equal" => when(
        ty != types::VOID && self.written_implementation(ty, "Equal")?.is_none() && self.is_comparable(ty)?,
      ),
      "Hash" => when(
        ty != types::VOID
          && self.written_implementation(ty, "Hash")?.is_none()
          && self.hash_problem(ty)?.is_none(),
      ),
      "ToReadonly" => when(ty != types::VOID && self.unfreezable(ty, &mut HashSet::new())?.is_none()),
      "Ordered" => when(valid_element(ElementRule::Ordered, ty)),
      "Display" => {
        when(self.written_implementation(ty, "Display")?.is_none() && self.part_without_text(ty)?.is_none())
      }
      "Neg" => (is_number(ty) && !is_unsigned(ty)).then(|| vec![ty, ty]),
      "Iterable" => {
        let item = if self.is_list(ty) {
          Some(self.payload_type(ty, 0))
        } else {
          self.written_implementation(ty, "Iterator")?.and_then(|found| found.first().copied())
        };
        item.map(|item| vec![item, types::EMPTY])
      }
      name if name == "Index" || !self.has_output(interface) => None,
      name => {
        if is_number(ty) || (ty == types::TEXT && name == "Add") {
          same()
        } else {
          None
        }
      }
    })
  }
}
