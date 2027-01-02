//! The type of the value of a decorator, which the recipe says with the one of
//! its field: `fn field<T>(value: T, @check: readonly Checked<T>[])`.

use super::notes::{Wanted, wanted};
use super::{PartCall, Recipe, rename};
use crate::ast::{Member, Parameter, Text, TypeItem, TypeKind, TypeNode};

/// `Checked<T>` of `@check: readonly Checked<T>[]`, where `T` is the place.
pub(super) struct WantedType {
  pub ty: TypeNode,
  pub generic: Text,
  /// The file of the recipe.
  pub home: Option<u32>,
}

/// None if the type does not depend on the one of the place.
pub(super) fn wanted_type(
  recipe: &Recipe<'_>,
  call: &PartCall<'_>,
  parameter: &Parameter,
) -> Option<WantedType> {
  let function = recipe.part(call.part).filter(|_| matches!(call.part, "field" | "finish"))?;
  // What makes a value has its type first, and what reads one has it in `value`.
  let generic = match call.ty {
    Some(_) => function.generics.first(),
    None => {
      let value = function.parameters.iter().find(|parameter| &*parameter.name.text == "value")?;
      let ty = value.ty.as_ref().filter(|ty| matches!(ty.kind, TypeKind::Name { .. }))?;
      function.generics.iter().find(|generic| generic.name.text == ty.name.text)
    }
  }?;
  let mut ty = parameter.ty.as_ref()?;
  while let TypeKind::Readonly(inner) | TypeKind::List { element: inner, .. } = &ty.kind {
    ty = inner;
  }
  if wanted(parameter) == Wanted::Optional
    && let TypeKind::Name { arguments } | TypeKind::Family { arguments } = &ty.kind
  {
    ty = arguments.first()?;
  }
  let (mut depends, mut open) = (false, false);
  rename(&mut ty.clone(), call.span, &mut |name| {
    let found = function.generics.iter().find(|generic| &*generic.name.text == name);
    depends |= found.is_some_and(|found| found.name.text == generic.name.text);
    open |= found.is_some_and(|found| found.name.text != generic.name.text);
    None
  });
  let generic = generic.name.text.clone();
  (depends && !open).then(|| WantedType { ty: ty.clone(), generic, home: recipe.home })
}

/// Puts a type where another one has its parameter.
pub(super) fn replace(node: &mut TypeNode, generic: &str, ty: &TypeNode) {
  match &mut node.kind {
    TypeKind::Name { arguments } | TypeKind::Family { arguments } => {
      if &*node.name.text == generic && arguments.is_empty() {
        *node = ty.clone();
      } else {
        arguments.iter_mut().for_each(|node| replace(node, generic, ty));
      }
    }
    TypeKind::Shape { fields, .. } | TypeKind::Tuple { values: fields } => {
      fields.iter_mut().filter_map(|field| field.ty.as_mut()).for_each(|node| replace(node, generic, ty));
    }
    TypeKind::List { element: inner, .. } | TypeKind::Readonly(inner) | TypeKind::Spread(inner) => {
      replace(inner, generic, ty);
    }
    TypeKind::Function { parameters, result, error } => {
      let inside = parameters.iter_mut().chain([&mut **result]).chain(error.as_deref_mut());
      inside.for_each(|node| replace(node, generic, ty));
    }
  }
}

/// The type of a field, or the one that has the decorator. None if it changes
/// with the parameters of the type, so the arguments have to say it.
pub(super) fn place_type(definition: &TypeItem, member: Option<&Member>) -> Option<TypeNode> {
  let own = |name: &str| definition.generics.iter().any(|generic| &*generic.name.text == name);
  let Some(member) = member else {
    let name = definition.name.clone();
    let kind = TypeKind::Name { arguments: Vec::new() };
    return definition.generics.is_empty().then(|| TypeNode { name, kind, frozen: Vec::new() });
  };
  let mut ty = member.ty.clone()?;
  let (span, mut open) = (ty.name.span, false);
  rename(&mut ty, span, &mut |name| {
    open |= own(name) || (name == "Self" && !definition.generics.is_empty());
    (name == "Self").then(|| definition.name.text.clone())
  });
  (!open).then_some(ty)
}
