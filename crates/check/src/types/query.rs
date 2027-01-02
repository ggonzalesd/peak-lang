//! Questions about one type number.

use std::mem::discriminant;

use peak_bytecode::program::{Type, types};
use peak_ir::FunctionId;

use crate::state::{Checker, Definition, Kind, Variant};

impl Checker<'_> {
  /// Only for numbers from `FIRST_ENUM`.
  pub(crate) fn definition(&self, ty: Type) -> &Definition {
    &self.types[(ty - types::FIRST_ENUM) as usize]
  }

  pub(crate) fn definition_mut(&mut self, ty: Type) -> &mut Definition {
    &mut self.types[(ty - types::FIRST_ENUM) as usize]
  }

  pub(crate) fn next_type(&self) -> Type {
    types::FIRST_ENUM + self.types.len() as Type
  }

  pub(crate) fn kind(&self, ty: Type) -> Option<Kind> {
    (ty >= types::FIRST_ENUM).then(|| self.definition(ty).kind)
  }

  /// Compares the variant only, not the data of `Method` and `Array`.
  pub(crate) fn has_kind(&self, ty: Type, kind: Kind) -> bool {
    self.kind(ty).is_some_and(|found| discriminant(&found) == discriminant(&kind))
  }

  /// The function and whether it is bound, in a reference to a method.
  pub(crate) fn method_of(&self, ty: Type) -> Option<(FunctionId, bool)> {
    match self.kind(ty) {
      Some(Kind::Method { function, bound }) => Some((function, bound)),
      _ => None,
    }
  }

  pub(crate) fn is_method(&self, ty: Type) -> bool {
    self.method_of(ty).is_some()
  }

  pub(crate) fn is_struct(&self, ty: Type) -> bool {
    self.has_kind(ty, Kind::Record)
  }

  /// A list or an array.
  pub(crate) fn is_list(&self, ty: Type) -> bool {
    matches!(self.kind(ty), Some(Kind::List | Kind::Array { .. }))
  }

  /// `readonly T[]`, which nobody can change.
  pub(crate) fn is_readonly_list(&self, ty: Type) -> bool {
    self.is_list(ty) && self.is_readonly(ty)
  }

  /// `readonly fn()`, which only uses what never changes.
  pub(crate) fn is_readonly_function(&self, ty: Type) -> bool {
    self.kind(ty) == Some(Kind::Function) && self.definition(ty).frozen.first() == Some(&true)
  }

  /// The type that has the methods. A readonly one has its own.
  pub(crate) fn method_owner(&self, ty: Type) -> Type {
    if self.is_readonly(ty) { ty } else { self.layout(ty) }
  }

  pub(crate) fn is_enum(&self, ty: Type) -> bool {
    matches!(self.kind(ty), Some(Kind::Enum | Kind::Option | Kind::Result))
  }

  pub(crate) fn is_failure(&self, ty: Type) -> bool {
    matches!(self.kind(ty), Some(Kind::Option | Kind::Result))
  }

  /// The type that the VM sees. A view shares the record of its base.
  pub(crate) fn layout(&self, ty: Type) -> Type {
    match ty >= types::FIRST_ENUM {
      true => self.definition(ty).base.unwrap_or(ty),
      false => ty,
    }
  }

  /// The members of a type, which a view takes from its base.
  pub(crate) fn members(&self, ty: Type) -> &[Variant] {
    let source = self.definition(ty);
    match source.base {
      // A readonly type has its own ones, with what is inside also readonly.
      Some(base) if source.members.is_empty() => &self.definition(base).members,
      _ => &source.members,
    }
  }

  pub(crate) fn payload_type(&self, ty: Type, index: usize) -> Type {
    self.members(ty)[index].payload
  }

  pub(crate) fn nesting(&self, ty: Type) -> u32 {
    if ty < types::FIRST_ENUM { 0 } else { self.definition(ty).nesting }
  }

  /// Contains a type parameter.
  pub(crate) fn is_abstract(&self, ty: Type) -> bool {
    ty >= types::FIRST_ENUM && self.definition(ty).is_abstract
  }

  pub(crate) fn is_tuple(&self, ty: Type) -> bool {
    self.is_struct(ty)
      && self.definition(ty).name.is_none()
      && self.members(ty).first().is_some_and(|member| member.name.as_deref() == Some("000"))
  }

  /// A type that a program declared, which is not an `Option` or a `Result`.
  pub(crate) fn is_named(&self, ty: Type) -> bool {
    ty >= types::FIRST_ENUM
      && !self.is_method(ty)
      && !self.is_failure(ty)
      && self.definition(ty).name.is_some()
  }
}
