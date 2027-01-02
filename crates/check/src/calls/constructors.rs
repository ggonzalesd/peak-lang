//! Builds variants and structs.

use crate::base::{error, internal};
use crate::calls::arguments::{call_arguments, only_argument};
use crate::expressions::expression::{ChainKind, require, upcoming};
use crate::generics::infer::{Inference, start_inference};
use crate::state::{Chain, Checker, Kind, Literal, Scope, Variant};
use crate::types::insert_field;
use peak_bytecode::program::{Type, types};
use peak_ir::{Op, Slot};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Expr, ExprKind, FieldValue};

impl<'t> Checker<'t> {
  pub(crate) fn construct(&mut self, ty: Type, tag: u32, span: Span) -> Type {
    self.emit(Op::Variant(tag), ty, span);
    ty
  }

  fn open_inference(&self, ty: Type, open: bool) -> Result<Inference> {
    if !open {
      return Ok(start_inference(Scope::default()));
    }
    let generic = self.definition(ty).generic.ok_or_else(|| internal("an open type that is not generic"))?;
    Ok(start_inference(self.generics[generic].scope.clone()))
  }

  fn variant_of(&self, ty: Type, tag: usize) -> Result<Variant> {
    self.members(ty).get(tag).cloned().ok_or_else(|| internal("a variant that is not there"))
  }

  /// The type of a variant that is written where a readonly one is expected.
  fn born_variant(&mut self, ty: Type, open: bool, chain: &Chain<'t>, after: Span) -> Result<(Type, bool)> {
    let rest = chain.nodes.get(chain.next..).unwrap_or_default();
    let ends = match rest {
      [_] => true,
      [_, last] => matches!(last.kind, ExprKind::Call { .. }),
      _ => false,
    };
    let hint = if ends { self.expected } else { types::EMPTY };
    Ok(match self.born_readonly(ty, open, hint, after)? {
      Some(readonly) => (readonly, false),
      None => (ty, open),
    })
  }

  /// Without arguments the type is a generic enum, and they are inferred.
  pub(crate) fn constructor(
    &mut self,
    ty: Type,
    open: bool,
    chain: &mut Chain<'t>,
    after: Span,
  ) -> Result<Type> {
    if !self.is_enum(ty) {
      return Err(error(after, "C245", "Expected an enum"));
    }
    let (ty, open) = self.born_variant(ty, open, chain, after)?;
    let next = require(chain, ChainKind::Member, after, '.')?;
    let ExprKind::Member { name, .. } = &next.kind else {
      return Err(internal("not a member"));
    };
    let tag = self.member_index(ty, name)?;
    let mut variant = self.variant_of(ty, tag)?;
    let mut call = None;
    let mut count = 0;
    if variant.payload != types::EMPTY {
      let found = require(chain, ChainKind::Call, name.after, '(')?;
      count = variant.parts.len().max(1);
      if count == 1 {
        only_argument(found)?;
      }
      let written = call_arguments(found).len();
      if written != count {
        // An editor wants to know about the values that are already there.
        if self.notes.is_some() {
          for (argument, &part) in call_arguments(found).iter().zip(&variant.parts) {
            self.expected_expression(argument, if open { types::EMPTY } else { part })?;
          }
        }
        let text = variant.name.as_deref().unwrap_or("");
        let message = format!("Variant '{text}' takes {count} values");
        return Err(error(found.close, "C290", message));
      }
      call = Some(found);
    } else if upcoming(chain, ChainKind::Call).is_some() {
      return Err(error(name.after, "C235", "This variant takes no value"));
    }
    let arguments = call.map_or(&[][..], call_arguments);
    let mut inference = self.open_inference(ty, open)?;
    if open {
      let hint = self.final_type(chain);
      self.infer(&mut inference, ty, hint, true);
    }
    let mut values: Vec<(Type, Literal)> = Vec::with_capacity(count);
    for (index, argument) in arguments.iter().enumerate() {
      let part = variant.parts.get(index).copied().unwrap_or(variant.payload);
      let actual = if open {
        let (actual, group) = self.inferred_value(&mut inference, argument, part)?;
        self.escape(group);
        actual
      } else {
        self.expected_expression(argument, part)?
      };
      values.push((actual, self.literal));
    }
    let mut ty = ty;
    if open {
      let type_name = self.definition(ty).name.clone().unwrap_or_else(|| "".into());
      self.require_inferred(&mut inference, &type_name, name.span)?;
      let generic =
        self.definition(ty).generic.ok_or_else(|| internal("an open type that is not generic"))?;
      ty = self.instantiate_type(generic, &inference.types, name.span, false)?;
      variant = self.variant_of(ty, tag)?;
    }
    for (index, (argument, (actual, source))) in arguments.iter().zip(values).enumerate() {
      let part = variant.parts.get(index).copied().unwrap_or(variant.payload);
      let end = argument.whole();
      let value = if open { self.adapt(actual, source, part)? } else { actual };
      if self.as_expected(value, part, end)? != part {
        let start = format!("'{}' takes", clip(variant.name.as_deref().unwrap_or(""), 60));
        return Err(self.mismatch(end, "C234", &start, part, value));
      }
    }
    if variant.boxed {
      let order = (0..count as u32).collect();
      self.emit(Op::Struct { order }, variant.payload, name.span);
    }
    Ok(self.construct(ty, tag as u32, name.span))
  }

  /// `Some`, `None`, `Ok` and `Err`.
  pub(crate) fn standard_constructor(&mut self, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    let ExprKind::Name { name, .. } = &node.kind else {
      return Err(internal("not a name"));
    };
    let option = matches!(&*name.text, "Some" | "None");
    let kind = if option { Kind::Option } else { Kind::Result };
    let tag = u32::from(matches!(&*name.text, "None" | "Err"));
    let mut ty = self.expected;
    let mut payload = types::EMPTY;
    let (mut after, mut inside) = (name.after, name.span);
    if !option || tag == 0 {
      let call = require(chain, ChainKind::Call, after, '(')?;
      after = call.after;
      let inner =
        if self.kind(ty) == Some(kind) { self.payload_type(ty, tag as usize) } else { types::EMPTY };
      if inner == types::VOID && call_arguments(call).is_empty() {
        self.emit(Op::Unit, types::VOID, node.start);
        payload = types::VOID;
      } else {
        let argument = only_argument(call)?;
        inside = argument.whole();
        payload = self.expected_expression(argument, inner)?;
      }
    } else if upcoming(chain, ChainKind::Call).is_some() {
      return Err(error(after, "C235", "This variant takes no value"));
    }
    if option && tag == 0 {
      ty = self.standard_enum(Kind::Option, payload, types::EMPTY, after)?;
    } else if self.kind(ty) != Some(kind) {
      return Err(error(after, "C239", "Specify the enum type or use a typed return"));
    }
    let wanted = self.payload_type(ty, tag as usize);
    if wanted != payload {
      return Err(self.mismatch(inside, "C234", &format!("'{}' takes", name.text), wanted, payload));
    }
    Ok(self.construct(ty, tag, name.span))
  }

  /// The type of a generic struct is inferred when it is open.
  pub(crate) fn struct_literal(&mut self, ty: Type, open: bool, hint: Type, node: &'t Expr) -> Result<Type> {
    let ExprKind::Struct { fields, spread, .. } = &node.kind else {
      return Err(internal("not a struct literal"));
    };
    let record = self.definition(ty).name.clone().unwrap_or_else(|| "".into());
    if self.is_pointer(ty) {
      let message = format!("Only C makes a '{record}', because it is a pointer");
      return Err(error(node.start, "C351", message));
    }
    if !self.inside_impl(ty) && self.members(ty).iter().any(|member| member.restricted) {
      let message = format!("Only impl {record} can construct this struct");
      return Err(error(node.start, "C268", message));
    }
    let (mut ty, mut open) = (ty, open);
    let mut copied = None;
    if let Some(spread) = spread {
      (ty, copied) = self.spread_value(ty, open, spread)?;
      open = false;
    }
    let mut order = Vec::with_capacity(fields.len());
    let mut seen = vec![false; self.members(ty).len()];
    let mut inference = self.open_inference(ty, open)?;
    if open {
      self.infer(&mut inference, ty, hint, true);
    }
    let mut values = Vec::with_capacity(fields.len());
    if fields.iter().any(|value| self.at_cursor(&value.name)) {
      self.offer_fields(ty, fields);
    }
    for value in fields {
      let index = self.member_index(ty, &value.name)?;
      let field = self.variant_of(ty, index)?;
      let visited = seen.get_mut(index).ok_or_else(|| internal("a field that is not there"))?;
      if *visited {
        let text = field.name.as_deref().unwrap_or("");
        return Err(error(value.name.after, "C252", format!("Duplicate field '{text}'")));
      }
      *visited = true;
      order.push(index as u32);
      if open {
        let (actual, group) = self.inferred_value(&mut inference, &value.value, field.payload)?;
        self.escape(group);
        values.push((actual, self.literal));
      } else {
        let found = self.expected_expression(&value.value, field.payload)?;
        if found != field.payload {
          return Err(self.wrong_field(value.value.whole(), &value.name.text, field.payload, found));
        }
      }
    }
    if let Some(slot) = copied {
      for index in (0..seen.len()).filter(|&index| !seen[index]) {
        self.read_field(slot, ty, index as u32, node.mark);
        order.push(index as u32);
      }
      seen.fill(true);
    }
    if let Some(missed) = seen.iter().position(|seen| !seen) {
      let name = self.members(ty).get(missed).and_then(|member| member.name.as_deref());
      let message = format!("Missing field '{}'", name.unwrap_or(""));
      return Err(error(node.close, "C254", message));
    }
    let mut built = ty;
    if open {
      self.require_inferred(&mut inference, &record, node.start)?;
      let generic =
        self.definition(ty).generic.ok_or_else(|| internal("an open type that is not generic"))?;
      built = self.instantiate_type(generic, &inference.types, node.start, false)?;
      self.adapt_fields(built, fields, &order, values)?;
    }
    self.emit(Op::Struct { order }, built, node.start);
    Ok(built)
  }

  /// The value after `...`, in a hidden variable, and its type.
  fn spread_value(&mut self, ty: Type, open: bool, value: &'t Expr) -> Result<(Type, Option<Slot>)> {
    let found = self.expected_expression(value, types::EMPTY)?;
    let layout = self.layout(found);
    let same = match open && self.is_struct(layout) {
      true => self.definition(layout).generic == self.definition(ty).generic,
      false => layout == ty,
    };
    if !same {
      let (wanted, found) = (self.type_text(ty), self.type_text(found));
      let message =
        format!("Expected '{}' after '...', but this is '{}'", clip(&wanted, 90), clip(&found, 90));
      return Err(error(value.start, "C253", message));
    }
    let slot = self.store_hidden(layout, value.start);
    Ok((layout, Some(slot)))
  }

  fn adapt_fields(
    &mut self,
    built: Type,
    fields: &'t [FieldValue],
    order: &[u32],
    values: Vec<(Type, Literal)>,
  ) -> Result<()> {
    for ((value, &index), (actual, source)) in fields.iter().zip(order).zip(values) {
      let field = self.variant_of(built, index as usize)?.payload;
      let end = value.value.whole();
      let adapted = self.adapt(actual, source, field)?;
      if self.as_expected(adapted, field, end)? != field {
        return Err(self.wrong_field(end, &value.name.text, field, adapted));
      }
    }
    Ok(())
  }

  pub(crate) fn anonymous_literal(&mut self, node: &'t Expr) -> Result<Type> {
    let ExprKind::Struct { is_record, fields: values, .. } = &node.kind else {
      return Err(internal("not a struct literal"));
    };
    let mut fields = Vec::with_capacity(values.len());
    let mut order = Vec::with_capacity(values.len());
    let context = self.expected;
    for (position, value) in values.iter().enumerate() {
      insert_field(&mut fields, &mut order, &value.name)?;
      let mut hint = types::EMPTY;
      if self.is_struct(context)
        && let Some(index) = self.find_member(context, &value.name.text)
      {
        hint = self.payload_type(context, index);
      }
      let payload = self.expected_expression(&value.value, hint)?;
      self.require_value(payload, value.value.start)?;
      let at = order.get(position).copied().ok_or_else(|| internal("a field without place"))?;
      fields.get_mut(at as usize).ok_or_else(|| internal("a field without place"))?.payload = payload;
    }
    let ty = self.intern_shape(&fields, *is_record);
    if *is_record {
      self.check_shape(ty, values, &order)?;
    }
    self.emit(Op::Struct { order }, ty, node.start);
    Ok(ty)
  }
}
