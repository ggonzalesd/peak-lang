//! Tells for which types an impl is, because its target can have parameters.

use peak_bytecode::program::{Type, types};

use crate::state::{Checker, ImplId, Kind, Scope};

impl<'t> Checker<'t> {
  /// The types that have to agree so that the two outer ones are the same.
  /// Absent if the outer ones already differ.
  fn parts(&self, a: Type, b: Type) -> Option<Vec<(Type, Type)>> {
    if a < types::FIRST_ENUM || b < types::FIRST_ENUM {
      return None;
    }
    let (left, right) = (self.definition(a), self.definition(b));
    if left.base.is_some() || right.base.is_some() {
      let same = left.frozen == right.frozen
        && left.tracking_receiver == right.tracking_receiver
        && left.is_readonly == right.is_readonly;
      return same.then(|| vec![(self.layout(a), self.layout(b))]);
    }
    if left.generic.is_some() || right.generic.is_some() {
      let pairs = left.arguments.iter().copied().zip(right.arguments.iter().copied());
      return (left.generic == right.generic).then(|| pairs.collect());
    }
    let (left, right) = (&left.members, &right.members);
    let same = self.kind(a) == self.kind(b) && left.len() == right.len() && !self.is_whole(a);
    if !same || (self.is_struct(a) && !self.same_shape(a, b)) {
      return None;
    }
    Some(left.iter().zip(right).map(|(one, other)| (one.payload, other.payload)).collect())
  }

  /// No type parameter can be inside, or it is one.
  fn is_whole(&self, ty: Type) -> bool {
    match self.kind(ty) {
      Some(Kind::Record) => self.definition(ty).name.is_some(),
      kind => matches!(kind, None | Some(Kind::Enum | Kind::Method { .. } | Kind::Parameter)),
    }
  }

  fn inner_types(&self, ty: Type) -> Vec<Type> {
    self.parts(ty, ty).unwrap_or_default().into_iter().map(|(part, _)| part).collect()
  }

  pub(crate) fn mentions(&self, ty: Type, wanted: Type) -> bool {
    ty == wanted || (self.is_abstract(ty) && self.inner_types(ty).iter().any(|&ty| self.mentions(ty, wanted)))
  }

  fn bind_types(&self, scope: &Scope, found: &mut [Option<Type>], pattern: Type, actual: Type) -> bool {
    if let Some(index) = scope.iter().position(|entry| entry.ty == pattern) {
      return *found[index].get_or_insert(actual) == actual;
    }
    if !self.is_abstract(pattern) || self.has_kind(pattern, Kind::Parameter) {
      return pattern == actual;
    }
    let Some(parts) = self.parts(pattern, actual) else { return false };
    parts.into_iter().all(|(pattern, actual)| self.bind_types(scope, found, pattern, actual))
  }

  /// What the parameters of the impl are for this type, if the impl is for it.
  pub(crate) fn match_impl(&self, implementation: ImplId, ty: Type) -> Option<Vec<Type>> {
    let found = &self.implementations[implementation];
    let mut arguments = vec![None; found.scope.len()];
    if !self.bind_types(&found.scope, &mut arguments, found.target, ty) {
      return None;
    }
    arguments.into_iter().collect()
  }

  /// Some type can be both targets. Their parameters can be any type, whatever
  /// their limits are: a new impl elsewhere could meet them.
  pub(crate) fn overlap(&self, a: Type, b: Type) -> bool {
    self.overlap_all(&[(a, b)])
  }

  pub(crate) fn overlap_all(&self, pairs: &[(Type, Type)]) -> bool {
    let mut known = Vec::new();
    pairs.iter().enumerate().all(|(index, &(a, b))| {
      // `Self` of an interface is a parameter, but not any type. `EMPTY` is a
      // function without an owner.
      let fixed = |&ty: &Type| ty == types::EMPTY || self.has_kind(ty, Kind::Parameter);
      let whole = index == 0 && [a, b].iter().any(fixed);
      if whole { a == b } else { self.can_agree(&mut known, a, b) }
    })
  }

  fn can_agree(&self, known: &mut Vec<(Type, Type)>, a: Type, b: Type) -> bool {
    let (a, b) = (resolved(known, a), resolved(known, b));
    // A limit can leave an argument open.
    if a == b || a == types::EMPTY || b == types::EMPTY {
      return true;
    }
    for (parameter, ty) in [(a, b), (b, a)] {
      if self.has_kind(parameter, Kind::Parameter) {
        let free = !self.occurs(known, parameter, ty);
        known.push((parameter, ty));
        return free;
      }
    }
    let Some(parts) = self.parts(a, b) else { return false };
    parts.into_iter().all(|(a, b)| self.can_agree(known, a, b))
  }

  /// `T` can never be `Option<T>`.
  fn occurs(&self, known: &[(Type, Type)], parameter: Type, ty: Type) -> bool {
    let ty = resolved(known, ty);
    ty == parameter
      || (self.is_abstract(ty) && self.inner_types(ty).iter().any(|&ty| self.occurs(known, parameter, ty)))
  }
}

fn resolved(known: &[(Type, Type)], mut ty: Type) -> Type {
  while let Some(&(_, next)) = known.iter().find(|(parameter, _)| *parameter == ty) {
    ty = next;
  }
  ty
}
