//! `readonly` before any type: nobody can change the value, nor what is inside.

use std::collections::HashSet;

use peak_bytecode::program::{Type, types};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{TypeKind, TypeNode};

use crate::base::error;
use crate::state::{Checker, Kind, Variant};

impl<'t> Checker<'t> {
  pub(crate) fn is_readonly(&self, ty: Type) -> bool {
    ty >= types::FIRST_ENUM && self.definition(ty).is_readonly
  }

  /// The type of a value that never changes again. It is the same type if its
  /// values already never change. What is inside comes readonly too, so
  /// `readonly User[]` is a list of `readonly User`. A parameter inside stays as
  /// it is, and only a type that never changes can take its place.
  pub(crate) fn readonly_type(&mut self, ty: Type, span: Span) -> Result<Type> {
    if ty < types::FIRST_ENUM || self.is_readonly(ty) || self.has_kind(ty, Kind::Function) {
      return Ok(ty);
    }
    let ty = self.layout(ty);
    let source = self.definition(ty);
    let (kind, generic, changes) = (source.kind, source.generic, source.changes);
    match kind {
      Kind::List | Kind::Array { .. } => {
        let length = if let Kind::Array { length } = kind { length } else { 0 };
        let element = self.readonly_type(self.payload_type(ty, 0), span)?;
        let list = self.list_type(element, length);
        Ok(self.intern_readonly(list))
      }
      Kind::Option | Kind::Result => {
        let success = self.readonly_type(self.payload_type(ty, 0), span)?;
        let failure = self.readonly_type(self.payload_type(ty, 1), span)?;
        self.standard_enum(kind, success, failure, span)
      }
      Kind::Record if source.is_record || self.is_cell(ty) || (source.is_extern && source.is_parallel) => {
        Ok(ty)
      }
      Kind::Record if source.name.is_none() => {
        let mut fields = self.members(ty).to_vec();
        for field in &mut fields {
          field.payload = self.readonly_type(field.payload, span)?;
        }
        let shape = self.intern_shape(&fields);
        Ok(if self.is_tuple(shape) { shape } else { self.intern_readonly(shape) })
      }
      Kind::Record | Kind::Enum => {
        let mut base = ty;
        if let Some(generic) = generic {
          let mut arguments = source.arguments.clone();
          // Only a function takes or gives the others, so they can change.
          let held = self.generics[generic].held.clone();
          for (argument, _) in arguments.iter_mut().zip(held).filter(|(_, held)| *held) {
            *argument = self.readonly_type(*argument, span)?;
          }
          base = self.instantiate_type(generic, &arguments, span, false)?;
        }
        if kind == Kind::Enum && !changes {
          return Ok(base);
        }
        let view = self.intern_readonly(base);
        self.complete_views(span)?;
        Ok(view)
      }
      Kind::Function | Kind::Method { .. } | Kind::Task | Kind::Parameter => Ok(ty),
    }
  }

  /// The type of a copy that can change, also what is inside.
  pub(crate) fn mutable_type(&mut self, ty: Type, span: Span) -> Result<Type> {
    if ty < types::FIRST_ENUM || self.has_kind(ty, Kind::Function) {
      return Ok(ty);
    }
    let ty = self.layout(ty);
    let source = self.definition(ty);
    match (source.kind, source.generic) {
      (Kind::List | Kind::Array { .. } | Kind::Option | Kind::Result, _) => {
        let first = self.mutable_type(self.payload_type(ty, 0), span)?;
        match self.kind(ty) {
          Some(Kind::Array { length }) => Ok(self.list_type(first, length)),
          Some(kind @ (Kind::Option | Kind::Result)) => {
            let second = self.mutable_type(self.payload_type(ty, 1), span)?;
            self.standard_enum(kind, first, second, span)
          }
          _ => Ok(self.list_type(first, 0)),
        }
      }
      (Kind::Record, None) if source.name.is_none() => {
        let mut fields = self.members(ty).to_vec();
        for field in &mut fields {
          field.payload = self.mutable_type(field.payload, span)?;
        }
        Ok(self.intern_shape(&fields))
      }
      (Kind::Record | Kind::Enum, Some(generic)) if !source.is_record && !self.is_cell(ty) => {
        let mut arguments = source.arguments.clone();
        for argument in &mut arguments {
          *argument = self.mutable_type(*argument, span)?;
        }
        self.instantiate_type(generic, &arguments, span, false)
      }
      _ => Ok(ty),
    }
  }

  fn intern_readonly(&mut self, base: Type) -> Type {
    if let Some(view) = self.definition(base).readonly {
      return view;
    }
    let view = self.new_view(base);
    self.definition_mut(base).readonly = Some(view);
    let named = self.is_named(base) && !self.has_kind(base, Kind::Parameter);
    let definition = self.definition_mut(view);
    definition.is_readonly = true;
    definition.frozen.fill(true);
    if named {
      self.incomplete.push(view);
    }
    view
  }

  /// `readonly T`, for a parameter that could be any type.
  pub(crate) fn readonly_parameter(&mut self, ty: Type) -> Type {
    let fixed = self.scope.iter().any(|entry| entry.ty == ty && entry.is_readonly);
    if fixed { ty } else { self.intern_readonly(ty) }
  }

  /// Gives the readonly types their members, once their base has all of them.
  pub(crate) fn complete_views(&mut self, span: Span) -> Result<()> {
    if !self.types_ready || self.instantiating != 0 {
      return Ok(());
    }
    while let Some(view) = self.incomplete.pop() {
      let base = self.layout(view);
      let mut members: Vec<Variant> = self.members(base).to_vec();
      for member in &mut members {
        member.readonly = true;
        for part in &mut member.parts {
          *part = self.readonly_type(*part, span)?;
        }
        member.payload = self.readonly_type(member.payload, span)?;
      }
      self.definition_mut(view).members = members;
    }
    Ok(())
  }

  /// What `readonly` before a written type means.
  pub(crate) fn readonly_annotation(&mut self, inner: &'t TypeNode, span: Span) -> Result<Type> {
    let ty = self.value_annotation(inner)?;
    if self.scouting {
      // Any type that never changes.
      return Ok(types::INTEGER);
    }
    if self.has_kind(ty, Kind::Function) {
      return Ok(self.readonly_function(ty));
    }
    if self.has_kind(ty, Kind::Parameter) {
      return Ok(self.readonly_parameter(ty));
    }
    let result = self.readonly_type(ty, span)?;
    let whole = self.scope.iter().any(|entry| entry.name == inner.name.text && entry.ty == ty);
    if !whole && self.layout(result) != self.layout(ty) {
      self.reject_open_parameter(inner, span)?;
    }
    if self.instantiating == 0 && !self.in_version() {
      self.unfrozen.push((result, span, self.module));
      self.prove_readonly()?;
    }
    Ok(result)
  }

  /// A `T` inside gives its values as they are, so they cannot change.
  fn reject_open_parameter(&self, node: &TypeNode, span: Span) -> Result<()> {
    let inside: Vec<&TypeNode> = match &node.kind {
      TypeKind::Name { arguments } | TypeKind::Family { arguments } => {
        let entry = self.scope.iter().find(|entry| entry.name == node.name.text);
        if let Some(entry) = entry {
          return self.reject_changeable(entry.ty, span);
        }
        arguments.iter().collect()
      }
      TypeKind::Shape { fields: members } | TypeKind::Tuple { values: members } => {
        members.iter().filter_map(|member| member.ty.as_ref()).collect()
      }
      TypeKind::List { element, .. } => vec![element],
      // It already says what it is.
      TypeKind::Readonly(_) | TypeKind::Function { .. } => Vec::new(),
    };
    inside.into_iter().try_for_each(|node| self.reject_open_parameter(node, span))
  }

  /// Replaces the base of a readonly type that had parameters.
  pub(crate) fn replaced_readonly(&mut self, base: Type, was_parameter: bool, span: Span) -> Result<Type> {
    if was_parameter {
      return match self.has_kind(base, Kind::Parameter) {
        true => Ok(self.readonly_parameter(base)),
        false => self.readonly_type(base, span),
      };
    }
    let result = self.readonly_type(base, span)?;
    if self.layout(result) != base
      && let Some(found) = self.members_changeable(base)
    {
      return Err(self.changeable_error(found, span));
    }
    Ok(result)
  }

  fn members_changeable(&self, ty: Type) -> Option<Type> {
    let source = self.definition(ty);
    let inside: Vec<Type> = match source.generic {
      Some(_) => source.arguments.clone(),
      None => source.members.iter().map(|member| member.payload).collect(),
    };
    inside.into_iter().find_map(|ty| self.changeable(ty, &mut Vec::new()))
  }

  /// The impls are known now.
  pub(crate) fn prove_readonly(&mut self) -> Result<()> {
    if !self.impls_ready {
      return Ok(());
    }
    for (ty, span, _) in std::mem::take(&mut self.unfrozen) {
      self.require_freezable(ty, span)?;
    }
    Ok(())
  }

  pub(crate) fn require_freezable(&mut self, ty: Type, span: Span) -> Result<()> {
    let Some(found) = self.unfreezable(ty, &mut HashSet::new())? else { return Ok(()) };
    let text = self.type_text(found);
    let reason = match self.kind(found) {
      Some(Kind::Function) => "could use what changes. Write 'readonly fn'",
      Some(Kind::Task | Kind::Method { .. }) => "changes while it runs",
      Some(Kind::Parameter) => "could be any type. Write <readonly T> or <T: ToReadonly>",
      _ => "has to be closed or belongs to one thread",
    };
    Err(error(span, "C369", format!("This cannot be readonly, because '{}' {reason}", clip(&text, 80))))
  }

  /// The type inside that has no readonly version, if there is one.
  pub(crate) fn unfreezable(&mut self, ty: Type, seen: &mut HashSet<Type>) -> Result<Option<Type>> {
    if ty < types::FIRST_ENUM || !seen.insert(ty) {
      return Ok(None);
    }
    match self.kind(ty) {
      Some(Kind::Parameter) => return Ok(None),
      Some(Kind::Function) => return Ok((!self.is_readonly_function(ty)).then_some(ty)),
      Some(Kind::Method { .. } | Kind::Task) => return Ok(Some(ty)),
      _ => {}
    }
    if self.is_cell(ty) {
      return Ok(None);
    }
    if self.is_type_map(ty) {
      return Ok(Some(ty));
    }
    if self.is_pointer(ty) {
      return Ok((!self.definition(ty).is_parallel).then_some(ty));
    }
    let base = self.layout(ty);
    if self.is_named(base) && !self.definition(base).is_record {
      for interface in ["Close", "AsyncClose"] {
        if self.written_implementation(base, interface)?.is_some() {
          return Ok(Some(base));
        }
      }
    }
    for member in self.members(ty).to_vec() {
      for part in member.parts.into_iter().chain([member.payload]) {
        if let Some(found) = self.unfreezable(part, seen)? {
          return Ok(Some(found));
        }
      }
    }
    Ok(None)
  }

  /// Nobody else has a value that is written here, so it can be readonly from
  /// the start if that is what the context expects.
  pub(crate) fn born_readonly(
    &mut self,
    ty: Type,
    open: bool,
    hint: Type,
    span: Span,
  ) -> Result<Option<Type>> {
    if !self.is_readonly(hint) || self.has_kind(hint, Kind::Parameter) {
      return Ok(None);
    }
    let same = match open {
      true => self.definition(hint).generic == self.definition(ty).generic,
      false => self.readonly_type(ty, span)? == hint,
    };
    Ok(same.then_some(hint))
  }

  /// Whether the two types only differ in who can change them.
  pub(crate) fn same_value_type(&mut self, left: Type, right: Type, span: Span) -> Result<bool> {
    if self.layout(left) == self.layout(right) {
      return Ok(true);
    }
    if !self.is_enum(left) && !self.is_struct(left) && !self.is_list(left) {
      return Ok(false);
    }
    Ok(self.readonly_type(left, span)? == self.readonly_type(right, span)?)
  }
}
