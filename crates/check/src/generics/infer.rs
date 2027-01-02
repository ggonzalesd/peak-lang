//! Finds the type arguments of a call or a literal from its values.

use peak_bytecode::number::{is_float, is_integer};
use peak_bytecode::program::{Type, types};
use peak_ir::Op;
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Expr, ExprKind, TypeNode};

use crate::base::{error, internal};
use crate::state::{Checker, GroupId, Kind, Literal, Scope, Variant};
use crate::types::written_arguments;

#[derive(Clone, Debug, Default)]
pub(crate) struct Inference {
  pub scope: Scope,
  /// `EMPTY` while unknown.
  pub types: Vec<Type>,
  /// A type from the context or from a literal number gives way to others.
  pub weak: Vec<bool>,
}

pub(crate) fn start_inference(scope: Scope) -> Inference {
  let count = scope.len();
  Inference { scope, types: vec![types::EMPTY; count], weak: vec![false; count] }
}

pub(crate) fn parameter_index(inference: &Inference, ty: Type) -> Option<usize> {
  inference.scope.iter().position(|entry| entry.ty == ty)
}

impl<'t> Checker<'t> {
  /// Two anonymous structs, or two anonymous records, with the same names.
  pub(crate) fn same_shape(&self, a: Type, b: Type) -> bool {
    self.definition(a).name.is_none()
      && self.definition(b).name.is_none()
      && self.definition(a).is_record == self.definition(b).is_record
      && self
        .members(a)
        .iter()
        .map(|member| &member.name)
        .eq(self.members(b).iter().map(|member| &member.name))
  }

  pub(crate) fn infer(&mut self, inference: &mut Inference, pattern: Type, actual: Type, weak: bool) {
    if !self.is_abstract(pattern) || actual == types::EMPTY {
      return;
    }
    if self.has_kind(pattern, Kind::Parameter) && self.is_readonly(pattern) {
      // A value that can change gives the type without its 'readonly'.
      let weak = weak || self.is_readonly(actual);
      return self.infer(inference, self.layout(pattern), actual, weak);
    }
    if let Some(index) = parameter_index(inference, pattern) {
      let known = inference.types[index];
      if known == actual {
        inference.weak[index] &= weak;
      }
      if known != types::EMPTY
        && (!inference.weak[index] || (weak && !(is_float(actual) && is_integer(known))))
      {
        return;
      }
      inference.types[index] = actual;
      inference.weak[index] = weak;
      return;
    }
    if actual < types::FIRST_ENUM {
      return;
    }
    let (a, b) = (self.layout(pattern), self.layout(actual));
    if !self.kind(b).is_some_and(|kind| self.has_kind(a, kind)) {
      return;
    }
    let (left, right) = (self.definition(a), self.definition(b));
    if let Some(generic) = left.generic {
      if right.generic == Some(generic) {
        let pairs: Vec<_> = left.arguments.iter().copied().zip(right.arguments.iter().copied()).collect();
        for (wanted, found) in pairs {
          self.infer(inference, wanted, found, weak);
        }
      }
      return;
    }
    if matches!(left.kind, Kind::Enum | Kind::Method { .. } | Kind::Parameter)
      || (left.kind == Kind::Record && !self.same_shape(a, b))
    {
      return;
    }
    let parts = |ty| self.members(ty).iter().map(|member| member.payload).collect::<Vec<_>>();
    let (wanted, found) = (parts(a), parts(b));
    for (wanted, found) in self.pair_parts(&wanted, &found) {
      self.infer(inference, wanted, found, weak);
    }
  }

  /// Replaces the parameters. `EMPTY` while some parameter is unknown.
  pub(crate) fn substitute(&mut self, inference: &Inference, ty: Type, span: Span) -> Result<Type> {
    if !self.is_abstract(ty) {
      return Ok(ty);
    }
    if let Some(index) = parameter_index(inference, ty) {
      let found = inference.types.get(index).copied();
      return found.ok_or_else(|| internal("too few type arguments"));
    }
    let source = self.definition(ty);
    let (kind, generic, base) = (source.kind, source.generic, source.base);
    if let Some(base) = base {
      let (frozen, tracking, readonly) =
        (source.frozen.clone(), source.tracking_receiver, source.is_readonly);
      let replaced = self.substitute(inference, base, span)?;
      return match replaced {
        types::EMPTY => Ok(types::EMPTY),
        _ if readonly => self.replaced_readonly(replaced, self.has_kind(base, Kind::Parameter), span),
        _ => Ok(self.intern_view(replaced, &frozen, tracking)),
      };
    }
    if let Some(generic) = generic {
      let count = self.generics[generic].scope.len();
      let parts: Vec<Type> = source.arguments.iter().take(count).copied().collect();
      let mut arguments = Vec::with_capacity(count);
      for part in parts {
        match self.substitute(inference, part, span)? {
          types::EMPTY => return Ok(types::EMPTY),
          argument => arguments.push(argument),
        }
      }
      return self.instantiate_type(generic, &arguments, span, false);
    }
    if matches!(kind, Kind::Method { .. } | Kind::Parameter) {
      return Ok(ty);
    }
    if kind == Kind::Function {
      let before: Vec<Type> = self.members(ty).iter().map(|member| member.payload).collect();
      let parts = self.substitute_parts(inference, &before, span)?;
      let unknown = parts.contains(&types::EMPTY) && !before.contains(&types::EMPTY);
      return Ok(if unknown { types::EMPTY } else { self.function_type(&parts) });
    }
    self.substitute_members(inference, ty, kind, span)
  }

  /// A list, an anonymous record or a standard enum.
  fn substitute_members(&mut self, inference: &Inference, ty: Type, kind: Kind, span: Span) -> Result<Type> {
    let mut members: Vec<Variant> = self.members(ty).to_vec();
    for member in &mut members {
      let before = member.payload;
      member.payload = self.substitute(inference, before, span)?;
      if member.payload == types::EMPTY && before != types::EMPTY {
        return Ok(types::EMPTY);
      }
    }
    let part = |index: usize| members.get(index).map_or(types::EMPTY, |member| member.payload);
    Ok(match kind {
      Kind::List => self.list_type(part(0), 0),
      Kind::Array { length } => self.list_type(part(0), length),
      Kind::Record if self.never_changes(ty) => self.record_shape(&members, span)?,
      Kind::Record => self.intern_shape(&members, false),
      Kind::Task => self.task_type(part(0)),
      _ => self.standard_enum(kind, part(0), part(1), span)?,
    })
  }

  pub(crate) fn replace(&mut self, scope: &Scope, arguments: &[Type], ty: Type, span: Span) -> Result<Type> {
    let inference = Inference { scope: scope.clone(), types: arguments.to_vec(), ..Inference::default() };
    self.substitute(&inference, ty, span)
  }

  /// An impl also tells the arguments of its interface, if there is only one.
  pub(crate) fn infer_from_bounds(&mut self, inference: &mut Inference) -> Result<()> {
    for index in 0..inference.scope.len() {
      let list = inference.scope[index].bounds;
      let mut next = 0;
      while inference.types[index] != types::EMPTY && next < self.bound_lists[list].len() {
        let bound = self.bound_lists[list][next].clone();
        next += 1;
        let (ty, mut position) = (inference.types[index], 0);
        let Some(actual) = self.next_implementation(ty, bound.interface, false, &mut position)? else {
          continue;
        };
        if self.next_implementation(ty, bound.interface, false, &mut position)?.is_some() {
          continue;
        }
        for (&wanted, &found) in bound.arguments.iter().zip(&actual.arguments) {
          self.infer(inference, wanted, found, false);
        }
      }
    }
    Ok(())
  }

  /// Evaluates a value whose expected type can depend on unknown types. The
  /// group of the value has not escaped yet.
  pub(crate) fn inferred_value(
    &mut self,
    inference: &mut Inference,
    value: &'t Expr,
    pattern: Type,
  ) -> Result<(Type, GroupId)> {
    if self.has_kind(pattern, Kind::Function) && self.is_abstract(pattern) {
      return self.inferred_function(inference, value, pattern);
    }
    if let ExprKind::List(values) = &value.kind
      && !values.is_empty()
      && self.kind(pattern) == Some(Kind::List)
      && self.has_kind(self.payload_type(pattern, 0), Kind::Function)
      && self.is_abstract(pattern)
    {
      return Ok((self.inferred_functions(inference, values, pattern, value.start)?, 0));
    }
    // The value decides whether a type that came from a readonly one is readonly.
    let open = parameter_index(inference, pattern)
      .is_some_and(|index| inference.weak[index] && self.is_readonly(inference.types[index]));
    let expected = if open { types::EMPTY } else { self.substitute(inference, pattern, value.start)? };
    let (mut actual, group) = self.expression_value(value, expected)?;
    self.require_value(actual, value.start)?;
    // Nobody else has a list that is written here.
    if expected == types::EMPTY
      && self.is_readonly_list(pattern)
      && matches!(value.kind, ExprKind::List(_) | ExprKind::Fill { .. })
    {
      actual = self.readonly_type(actual, value.start)?;
    }
    // The receiver of a method writes through its own view.
    if self.is_tracking(actual) {
      let layout = self.layout(actual);
      actual = self.as_expected(actual, layout, value.whole())?;
    }
    self.infer(inference, pattern, actual, self.literal.constant);
    self.infer_from_bounds(inference)?;
    Ok((actual, group))
  }

  /// A list of functions. Each one can give types to the next ones.
  fn inferred_functions(
    &mut self,
    inference: &mut Inference,
    values: &'t [Expr],
    pattern: Type,
    span: Span,
  ) -> Result<Type> {
    let element = self.payload_type(pattern, 0);
    let mut first = types::EMPTY;
    for value in values {
      let (found, group) = self.inferred_function(inference, value, element)?;
      self.escape(group);
      if first != types::EMPTY && found != first {
        return Err(self.mismatch(value.whole(), "C305", "The elements of this list are", first, found));
      }
      first = found;
    }
    let mut list = self.list_type(first, 0);
    if self.is_readonly_list(pattern) {
      list = self.readonly_type(list, span)?;
    }
    self.emit(Op::List { count: values.len() as u32 }, list, span);
    self.freeze(list, span);
    self.literal = Literal::default();
    self.origin = 0;
    Ok(list)
  }

  fn inferred_function(
    &mut self,
    inference: &mut Inference,
    value: &'t Expr,
    pattern: Type,
  ) -> Result<(Type, GroupId)> {
    let wanted: Vec<Type> = self.members(pattern).iter().map(|member| member.payload).collect();
    let mut parts = self.substitute_parts(inference, &wanted, value.start)?;
    self.open_pack(&wanted, &mut parts, value);
    if let (Some(last), Some(&result)) = (parts.last_mut(), wanted.last())
      && *last == types::EMPTY
    {
      *last = self.open_result(inference, value, result)?;
    }
    let (actual, group) = if matches!(value.kind, ExprKind::Lambda(_)) {
      let actual = self.lambda(value, Some(&parts))?;
      self.literal = Literal::default();
      (actual, 0)
    } else {
      let expected = self.substitute(inference, pattern, value.start)?;
      let (mut actual, group) = self.expression_value(value, expected)?;
      if self.is_method(actual) {
        actual = self.method_value(actual, value.start)?;
      }
      (actual, group)
    };
    if let (Some(&result), Some(found)) = (wanted.last(), self.members(actual).last())
      && self.has_kind(actual, Kind::Function)
      && self.has_kind(result, Kind::Option)
      && !self.has_kind(found.payload, Kind::Option)
    {
      let (result, found) = (self.type_text(result), self.type_text(found.payload));
      let message = format!("Expected a function that returns '{result}', but this one returns '{found}'");
      return Err(error(value.start, "C218", clip(&message, 255)));
    }
    // Only here it is known which function the value is.
    let mut actual = actual;
    if self.is_readonly_function(pattern) && self.has_kind(actual, Kind::Function) {
      let wanted = self.readonly_function(actual);
      actual = self.as_expected(actual, wanted, value.start)?;
    }
    self.infer(inference, pattern, actual, false);
    self.infer_from_bounds(inference)?;
    Ok((actual, group))
  }

  pub(crate) fn require_inferred(&mut self, inference: &mut Inference, name: &str, span: Span) -> Result<()> {
    self.infer_from_bounds(inference)?;
    for index in 0..inference.scope.len() {
      let list = inference.scope[index].bounds;
      let ty = inference.types[index];
      let mut next = 0;
      while ty != types::EMPTY && next < self.bound_lists[list].len() {
        let interface = self.bound_lists[list][next].interface;
        next += 1;
        if self.is_standard(interface, "Hash") && self.find_implementation(ty, interface, false)?.is_none() {
          self.reject_hash(ty, span)?;
        }
        if self.find_implementation(ty, interface, false)?.is_none() {
          let message = format!(
            "'{}' does not implement '{}'{}",
            peak_source::clip(&self.type_text(ty), 100),
            peak_source::clip(self.interface_name(interface), 80),
            self.derive_hint(ty, interface)
          );
          return Err(error(span, "C321", message));
        }
      }
    }
    for (entry, &ty) in inference.scope.iter().zip(&inference.types) {
      if ty == types::EMPTY {
        let message = format!("Cannot infer '{}'. Write the types, as in {name}<int>", entry.name);
        return Err(error(span, "C316", message));
      }
    }
    self.require_packs(&inference.scope, &inference.types, span)?;
    self.require_bounds(&inference.scope, &inference.types, 0, span)
  }

  pub(crate) fn explicit_types(
    &mut self,
    inference: &mut Inference,
    node: Option<&'t TypeNode>,
    known: usize,
  ) -> Result<()> {
    let Some(node) = node else { return Ok(()) };
    let count = inference.scope.len().saturating_sub(known);
    let written = written_arguments(node);
    if written.len() != count {
      let plural = if count == 1 { "" } else { "s" };
      let message = format!("'{}' needs {count} type argument{plural}", node.name.text);
      return Err(error(node.name.span, "C315", message));
    }
    for (index, argument) in written.iter().enumerate() {
      inference.types[known + index] = self.annotation(argument)?;
    }
    let scope = inference.scope.clone();
    self.require_packs(&scope[known..], &inference.types[known..], node.name.span)?;
    Ok(())
  }
}
