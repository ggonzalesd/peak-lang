//! What never changes: records and readonly lists.

use peak_bytecode::list::LIST_METHODS;
use peak_bytecode::program::{Type, types};
use peak_ir::Op;
use peak_source::{Diagnostic, Result, Span, clip};
use peak_syntax::ast::{ItemKind, Module, Name, TypeItem, TypeKind, TypeNode};

use crate::base::{error, internal};
use crate::calls::arguments::{call_arguments, unexpected_argument};
use crate::expressions::expression::{ChainKind, require};
use crate::notes::Meaning;
use crate::state::{Chain, Checker, InterfaceId, Kind};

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
    TypeKind::Shape { fields: members } | TypeKind::Tuple { values: members } => {
      members.iter().filter_map(|member| member.ty.as_ref()).any(mentions_self)
    }
    TypeKind::List { element: inner, .. } | TypeKind::Readonly(inner) => mentions_self(inner),
    TypeKind::Function { parameters, result, error } => {
      let error = error.as_deref().into_iter();
      parameters.iter().chain([&**result]).chain(error).any(mentions_self)
    }
  }
}

impl<'t> Checker<'t> {
  pub(crate) fn readonly_list(&mut self, list: Type) -> Type {
    self.intern_view(self.layout(list), &[true], false)
  }

  /// The receiver of a method, whose writes are recorded.
  pub(crate) fn is_tracking(&self, ty: Type) -> bool {
    (self.is_struct(ty) || self.is_list(ty)) && self.definition(ty).tracking_receiver
  }

  /// A list only becomes readonly with a copy, because someone else could
  /// still change it.
  pub(crate) fn check_list_access(&self, actual: Type, wanted: Type, span: Span) -> Result<()> {
    match (self.is_readonly_list(actual), self.is_readonly_list(wanted)) {
      (true, false) => {
        Err(error(span, "C273", "This list is readonly. Write .to_mutable() to have a copy that can change"))
      }
      (false, true) => {
        Err(error(span, "C273", "This list can change. Write .to_readonly() to have a copy that cannot"))
      }
      _ => Ok(()),
    }
  }

  /// Something is going to change the list. The method is empty for `list[i] =`.
  pub(crate) fn write_list(&mut self, ty: Type, method: &str, span: Span) -> Result<()> {
    if self.is_readonly_list(ty) {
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

  pub(crate) fn copied_list(&mut self, ty: Type, name: &Name, chain: &mut Chain<'t>) -> Result<Type> {
    let readonly = &*name.text == "to_readonly";
    if readonly == self.is_readonly_list(ty) {
      let message = if readonly { "This list is already readonly" } else { "This list can already change" };
      return Err(error(name.span, "C256", message));
    }
    self.note_copy(name, ty);
    let call = require(chain, ChainKind::Call, name.after, '(')?;
    if !call_arguments(call).is_empty() {
      return Err(error(unexpected_argument(call, 0), "C100", "Too many arguments"));
    }
    let layout = self.layout(ty);
    let result = if readonly { self.readonly_list(layout) } else { layout };
    let clone = LIST_METHODS.iter().position(|method| method.name == "clone");
    let method = clone.ok_or_else(|| internal("lists have no clone"))? as u32;
    let list = self.layout(self.payload_type(ty, 0));
    self.emit(Op::ListMethod { method, list }, result, name.span);
    self.reject_changeable(result, name.span)?;
    self.freeze(result, name.span);
    self.origin = 0;
    Ok(result)
  }

  /// Someone else could still change what is inside a readonly list.
  pub(crate) fn reject_changeable(&self, ty: Type, span: Span) -> Result<()> {
    if self.is_readonly_list(ty)
      && let Some(found) = self.changeable(ty, &mut Vec::new())
    {
      let (text, advice) = (self.type_text(found), self.advice(found));
      let message =
        format!("A readonly list never changes, but '{}' can{}", clip(&text, 80), clip(&advice, 90));
      return Err(error(span, "C340", message));
    }
    Ok(())
  }

  /// Other threads can read the readonly list on the stack without a copy, if
  /// nothing inside can change either.
  pub(crate) fn freeze(&mut self, ty: Type, span: Span) {
    if self.parallel && self.is_readonly_list(ty) && self.changeable(ty, &mut Vec::new()).is_none() {
      self.emit(Op::Freeze, types::EMPTY, span);
    }
  }

  pub(crate) fn note_copy(&self, name: &Name, ty: Type) {
    self.note_given(name, "list", Meaning::Method, || {
      let list = self.type_text(self.layout(ty));
      if self.is_readonly_list(ty) { format!("() -> {list}") } else { format!("() -> readonly {list}") }
    });
  }

  /// A method makes or takes values of the type that implements the interface.
  /// A readonly list needs its own impl for that.
  pub(crate) fn makes_self(&self, interface: InterfaceId) -> bool {
    self.declared_methods(interface).iter().any(|method| {
      let parameters = method.parameters.iter().filter_map(|parameter| parameter.ty.as_ref());
      let written = parameters.chain(&method.yields).chain(&method.result).chain(&method.error);
      method.is_static || written.into_iter().any(mentions_self)
    })
  }

  /// The type whose impls a value uses. A readonly list can use the ones of a
  /// list.
  pub(crate) fn implementing_type(&self, ty: Type, interface: InterfaceId) -> Type {
    if !self.is_readonly_list(ty) || self.makes_self(interface) {
      return ty;
    }
    let mut ids = 0..self.implementations.len();
    let written = ids
      .any(|id| self.implementations[id].interface == Some(interface) && self.match_impl(id, ty).is_some());
    if written { ty } else { self.layout(ty) }
  }

  /// The type inside that can change, if there is one.
  pub(crate) fn changeable(&self, ty: Type, seen: &mut Vec<Type>) -> Option<Type> {
    if ty < types::FIRST_ENUM || seen.contains(&ty) {
      return None;
    }
    seen.push(ty);
    // What it takes and returns is not inside it.
    if self.is_readonly_function(ty) {
      return None;
    }
    let source = self.definition(self.layout(ty));
    let inside = match source.kind {
      // Its versions are checked with the real type.
      Kind::Parameter => return None,
      Kind::Record if source.is_record || self.is_cell(ty) => return None,
      Kind::Record => self.is_tuple(ty),
      Kind::List | Kind::Array { .. } => self.is_readonly_list(ty),
      Kind::Enum | Kind::Option | Kind::Result => true,
      Kind::Function | Kind::Method { .. } | Kind::Task => false,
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

  /// How to write a type that can change as one that cannot.
  fn advice(&self, found: Type) -> String {
    let text = self.type_text(found);
    match self.kind(found) {
      Some(Kind::List | Kind::Array { .. } | Kind::Function) => format!(". Write 'readonly {text}'"),
      Some(Kind::Record) if self.is_named(found) && self.definition(found).module == self.module => {
        format!(". Make '{text}' a record")
      }
      _ => String::new(),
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
      let message = match version {
        true => format!("A record never changes, but '{text}' can, in the field '{name}'"),
        false => format!("A record never changes, but '{text}' can{}", clip(&advice, 90)),
      };
      Some((index, message))
    })
  }

  fn check_record(&self, item: &TypeItem, this: Type) -> Option<Box<Diagnostic>> {
    let (index, message) = self.record_problem(this, false)?;
    let ty = item.members.get(index)?.ty.as_ref()?;
    Some(error(ty.name.span, "C340", message))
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

  /// The versions of generic records, such as `Page<User>`, and the readonly
  /// lists that the program writes.
  pub(crate) fn prove_records(&mut self) -> Result<()> {
    if !self.types_ready || self.instantiating != 0 {
      return Ok(());
    }
    std::mem::take(&mut self.unproved).into_iter().try_for_each(|(ty, span, _)| self.prove(ty, span))
  }

  fn prove(&self, ty: Type, span: Span) -> Result<()> {
    if self.is_readonly_list(ty) {
      return self.reject_changeable(ty, span);
    }
    self.record_problem(ty, true).map_or(Ok(()), |(_, message)| Err(error(span, "C340", message)))
  }
}
