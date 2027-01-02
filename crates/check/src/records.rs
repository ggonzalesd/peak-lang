//! What never changes: records and readonly lists.

use peak_bytecode::list::LIST_METHODS;
use peak_bytecode::program::{Type, types};
use peak_ir::Op;
use peak_source::{Diagnostic, Result, Span, clip};
use peak_syntax::ast::{FieldValue, ItemKind, Module, Name, TypeItem, TypeKind, TypeNode};

use crate::base::{error, internal};
use crate::calls::arguments::{call_arguments, unexpected_argument};
use crate::expressions::expression::{ChainKind, require};
use crate::notes::Meaning;
use crate::state::{Chain, Checker, InterfaceId, Kind, Variant};

/// The methods that copy a list to one that cannot change, and back.
pub(crate) const COPIES: [&str; 2] = ["to_readonly", "to_mutable"];

/// The methods that change their list.
pub(crate) const CHANGES: [&str; 12] = [
  "reserve",
  "push",
  "insert",
  "extend",
  "pop",
  "remove",
  "clear",
  "sort",
  "reverse",
  "set",
  "sort_by",
  "sort_with",
];

fn mentions_self(node: &TypeNode) -> bool {
  match &node.kind {
    TypeKind::Name { arguments } => &*node.name.text == "Self" || arguments.iter().any(mentions_self),
    TypeKind::Family { arguments } => arguments.iter().any(mentions_self),
    TypeKind::Shape { fields: members, .. } | TypeKind::Tuple { values: members } => {
      members.iter().filter_map(|member| member.ty.as_ref()).any(mentions_self)
    }
    TypeKind::List { element: inner, .. } | TypeKind::Readonly(inner) | TypeKind::Spread(inner) => {
      mentions_self(inner)
    }
    TypeKind::Function { parameters, result, error } => {
      let error = error.as_deref().into_iter();
      parameters.iter().chain([&**result]).chain(error).any(mentions_self)
    }
  }
}

impl<'t> Checker<'t> {
  /// The receiver of a method, whose writes are recorded.
  pub(crate) fn is_tracking(&self, ty: Type) -> bool {
    (self.is_struct(ty) || self.is_list(ty)) && self.definition(ty).tracking_receiver
  }

  /// Something is going to change the list. The method is empty for `list[i] =`.
  pub(crate) fn write_list(&mut self, ty: Type, method: &str, span: Span) -> Result<()> {
    if self.is_readonly_list(ty) {
      if let Some(problem) = self.twin_problem(span) {
        return Err(problem);
      }
      let message = match method {
        "" => "This list is readonly, so its elements cannot change".into(),
        _ => format!("This list is readonly, so it has no '{method}'"),
      };
      return Err(error(span, "C271", message));
    }
    if self.definition(ty).tracking_receiver {
      self.mark_write(0);
    }
    Ok(())
  }

  /// `to_readonly` and `to_mutable` copy everything that the other type could
  /// not share.
  pub(crate) fn copied_value(&mut self, ty: Type, name: &Name, chain: &mut Chain<'t>) -> Result<Type> {
    let readonly = &*name.text == "to_readonly";
    let result = match readonly {
      true if self.has_kind(ty, Kind::Parameter) => self.readonly_parameter(ty),
      true => self.readonly_type(ty, name.span)?,
      false => self.mutable_type(ty, name.span)?,
    };
    self.note_copy(name, ty, result);
    let call = require(chain, ChainKind::Call, name.after, '(')?;
    if !call_arguments(call).is_empty() {
      return Err(error(unexpected_argument(call, 0), "C100", "Too many arguments"));
    }
    self.require_freezable(ty, name.span)?;
    self.origin = 0;
    if result == ty && (readonly || ty < types::FIRST_ENUM) {
      return Ok(result);
    }
    // What is inside stays readonly in a list that can change.
    let element = if self.is_list(ty) { self.payload_type(ty, 0) } else { types::EMPTY };
    if self.is_list(ty) && element == self.payload_type(result, 0) {
      let clone = LIST_METHODS.iter().position(|method| method.name == "clone");
      let method = clone.ok_or_else(|| internal("lists have no clone"))? as u32;
      self.emit(Op::ListMethod { method, list: self.layout(element) }, result, name.span);
    } else {
      self.emit(Op::Copy { thaws: !readonly }, result, name.span);
    }
    self.freeze(result, name.span);
    Ok(result)
  }

  /// A value of this type could change after someone took it as readonly.
  pub(crate) fn reject_changeable(&self, ty: Type, span: Span) -> Result<()> {
    match self.changeable(ty, &mut Vec::new()) {
      Some(found) => Err(self.changeable_error(found, span)),
      None => Ok(()),
    }
  }

  pub(crate) fn changeable_error(&self, found: Type, span: Span) -> Box<Diagnostic> {
    let text = self.type_text(found);
    let text = clip(&text, 80);
    error(span, "C340", format!("'{text}' can change, and this needs 'readonly {text}'"))
  }

  /// Other threads can read the readonly list on the stack without a copy, if
  /// nothing inside can change either.
  pub(crate) fn freeze(&mut self, ty: Type, span: Span) {
    if self.parallel && self.is_readonly(ty) && !self.is_enum(ty) {
      self.emit(Op::Freeze, types::EMPTY, span);
    }
  }

  pub(crate) fn note_copy(&self, name: &Name, ty: Type, result: Type) {
    let owner = if self.is_list(ty) { "list" } else { "value" };
    self.note_given(name, owner, Meaning::Method, || format!("() -> {}", self.type_text(result)));
  }

  /// A method makes values of the type that implements the interface. A
  /// readonly type needs its own impl for that.
  pub(crate) fn makes_self(&self, interface: InterfaceId) -> bool {
    self.declared_methods(interface).iter().any(|method| {
      let written = method.yields.iter().chain(&method.result).chain(&method.error);
      method.is_static || written.into_iter().any(mentions_self)
    })
  }

  /// The readonly interface of the method being checked, in the version of its
  /// impl for the readonly type.
  pub(crate) fn twin_interface(&self) -> Option<&str> {
    let found = self.implementations.get(self.declared_function()?.implementation?)?;
    let interface = found.interface.filter(|&interface| found.is_twin && self.keeps_this(interface))?;
    Some(clip(self.interface_name(interface), 60))
  }

  /// Why the code being checked cannot change `this`, if it is for a readonly
  /// type only because its impl or its interface are readonly.
  pub(crate) fn twin_problem(&self, span: Span) -> Option<Box<Diagnostic>> {
    let id = self.declared_function()?.implementation?;
    self.implementations.get(id).filter(|found| found.is_twin)?;
    let message = match self.twin_interface() {
      Some(name) => format!("'{name}' is a readonly interface, so this cannot change 'this'"),
      None => "This is a 'readonly impl', so it cannot change 'this'. Put it in another 'impl'".into(),
    };
    Some(error(span, "C271", message))
  }

  /// A method of the type that a readonly one does not have.
  pub(crate) fn changing_method(&mut self, owner: Type, name: &Name) -> Result<Option<Box<Diagnostic>>> {
    if !self.is_readonly(owner) || self.find_method(self.layout(owner), &name.text)?.is_none() {
      return Ok(None);
    }
    let text = self.type_text(owner);
    let own = !self.is_list(owner) && self.definition(owner).module == self.module;
    let advice = if own { ". If it does not, put it in a 'readonly impl'" } else { "" };
    let message =
      format!("'{}' can change its value, and this is a '{}'{advice}", clip(&name.text, 60), clip(&text, 80));
    Ok(Some(error(name.span, "C272", message)))
  }

  /// Nobody can change the fields of its values. A `parallel struct` can have
  /// an `Atomic` inside, which puts order in its own changes.
  pub(crate) fn never_changes(&self, ty: Type) -> bool {
    let source = self.definition(self.layout(ty));
    source.is_record || source.is_parallel || self.is_cell(ty)
  }

  /// The type inside that can change, if there is one.
  pub(crate) fn changeable(&self, ty: Type, seen: &mut Vec<Type>) -> Option<Type> {
    if ty < types::FIRST_ENUM || seen.contains(&ty) {
      return None;
    }
    seen.push(ty);
    // What it takes and returns is not inside it.
    if self.is_readonly_function(ty) || self.is_readonly(ty) {
      return None;
    }
    let source = self.definition(self.layout(ty));
    let inside = match source.kind {
      // Its versions are checked with the real type.
      Kind::Parameter => return None,
      Kind::Record if self.never_changes(ty) => return None,
      Kind::Record => self.is_tuple(ty),
      Kind::List | Kind::Array { .. } => false,
      Kind::Enum | Kind::Option | Kind::Result => true,
      Kind::Function | Kind::Method { .. } | Kind::Task | Kind::Spread => false,
    };
    if !inside {
      return Some(ty);
    }
    self.members(ty).iter().find_map(|member| {
      let parts = member.parts.iter().copied();
      let payload = member.parts.is_empty().then_some(member.payload);
      parts.chain(payload).find_map(|part| self.changeable(part, seen))
    })
  }

  /// The values of the type have some of the other one inside.
  pub(crate) fn holds(&self, ty: Type, wanted: Type, seen: &mut Vec<Type>) -> bool {
    self.any_inside(ty, seen, &|inside| inside == wanted)
  }

  /// Also gives in `seen` the types that it has gone through.
  pub(crate) fn any_inside(&self, ty: Type, seen: &mut Vec<Type>, found: &dyn Fn(Type) -> bool) -> bool {
    if found(ty) {
      return true;
    }
    if ty < types::FIRST_ENUM || seen.contains(&ty) || self.has_kind(ty, Kind::Function) {
      return false;
    }
    seen.push(ty);
    self.members(ty).iter().any(|member| {
      let mut parts = member.parts.iter().copied().chain([member.payload]);
      parts.any(|part| self.any_inside(part, seen, found))
    })
  }

  /// How to write a type that can change as one that cannot.
  pub(crate) fn advice(&self, found: Type) -> String {
    let text = self.type_text(found);
    let anonymous = self.is_struct(found) && !self.is_named(found);
    if anonymous || self.kind(found) == Some(Kind::Task) || self.is_type_map(found) || self.is_pointer(found)
    {
      return String::new();
    }
    match self.is_struct(found) && self.definition(found).module == self.module {
      true => format!(". Write 'readonly {text}', or make it a record"),
      false => format!(". Write 'readonly {text}'"),
    }
  }

  /// The first field that could change, and why.
  fn record_problem(&self, record: Type, version: bool) -> Option<(usize, String)> {
    self.members(record).iter().enumerate().find_map(|(index, member)| {
      let found = self.changeable(member.payload, &mut Vec::new())?;
      let text = self.type_text(found);
      let advice = self.advice(found);
      let name = member.name.as_deref().unwrap_or("");
      let (text, name) = (clip(&text, 80), clip(name, 60));
      let (owner, can, other) = match self.definition(self.layout(record)).is_parallel {
        true if advice.is_empty() || self.has_kind(found, Kind::Function) => {
          ("Several threads have a parallel struct", "can change", "")
        }
        true => ("Several threads have a parallel struct", "can change", ", or use a Mutex"),
        false => ("A record never changes", "can", ""),
      };
      let message = match version {
        true => format!("{owner}, but '{text}' {can}, in the field '{name}'"),
        false => format!("{owner}, but '{text}' {can}{}{other}", clip(&advice, 90)),
      };
      Some((index, message))
    })
  }

  pub(crate) fn check_record(&self, item: &TypeItem, this: Type) -> Option<Box<Diagnostic>> {
    let (index, message) = self.record_problem(this, false)?;
    let ty = item.members.get(index)?.ty.as_ref()?;
    Some(error(ty.name.span, self.record_code(this), message))
  }

  fn record_code(&self, ty: Type) -> &'static str {
    if self.definition(self.layout(ty)).is_parallel { "C370" } else { "C340" }
  }

  /// Every type is known now.
  pub(crate) fn check_records(&mut self) {
    let tree = self.tree;
    for (module, script) in tree.scripts.iter().enumerate() {
      self.module = Module::File(module as u32);
      for item in &script.items {
        let ItemKind::Type(definition) = &item.kind else { continue };
        if !definition.is_record {
          continue;
        }
        self.attempt(|checker| {
          let this = checker.declared_type(definition)?;
          checker.check_record(definition, this).map_or(Ok(()), Err)
        });
      }
    }
    for (ty, span, module) in std::mem::take(&mut self.unproved) {
      self.module = module;
      self.attempt(|checker| checker.prove(ty, span));
    }
    self.module = Module::File(tree.scripts.len() as u32);
  }

  /// A value like `record { ... }`, whose fields are in `order`.
  pub(crate) fn check_shape(&self, ty: Type, values: &[FieldValue], order: &[u32]) -> Result<()> {
    let Some((index, message)) = self.record_problem(ty, false) else { return Ok(()) };
    let written = order.iter().position(|&place| place as usize == index);
    let value = written.and_then(|position| values.get(position));
    let value = value.ok_or_else(|| internal("a field without value"))?;
    Err(error(value.value.whole(), "C340", message))
  }

  /// An anonymous record, or the version of one.
  pub(crate) fn record_shape(&mut self, fields: &[Variant], span: Span) -> Result<Type> {
    let ty = self.intern_shape(fields, true);
    self.unproved.push((ty, span, self.module));
    self.prove_records()?;
    Ok(ty)
  }

  /// The versions of generic records, such as `Page<User>`, and the readonly
  /// lists that the program writes.
  pub(crate) fn prove_records(&mut self) -> Result<()> {
    if !self.types_ready || self.instantiating != 0 {
      return Ok(());
    }
    std::mem::take(&mut self.unproved).into_iter().try_for_each(|(ty, span, _)| self.prove(ty, span))
  }

  fn prove(&self, ty: Type, span: Span) -> Result<()> {
    self
      .record_problem(ty, true)
      .map_or(Ok(()), |(_, message)| Err(error(span, self.record_code(ty), message)))
  }
}
