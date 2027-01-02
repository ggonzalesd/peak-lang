//! The names that can go at the cursor of an editor.
//!
//! The editor writes `CURSOR` there. No program declares that name, so the
//! checker ends in the code that explains an unknown one, and there it knows
//! every name that was valid.

use std::collections::HashSet;

use peak_bytecode::list::{LIST_METHODS, valid_element};
use peak_bytecode::number;
use peak_bytecode::program::{Type, types};
use peak_bytecode::text::TEXT_METHODS;
use peak_ir::FunctionId;
use peak_source::{Result, Span};
use peak_syntax::ast::{FieldValue, Item, ItemKind, Module, Name, Text};
use peak_syntax::{Export, find_export};

use crate::imports::exported_name;
use crate::lists::LIST_FUNCTIONS;
use crate::notes::{Meaning, Note, macro_part};
use crate::records::{CHANGES, COPIES};
use crate::state::{Checker, Import, InterfaceId, Kind};
use crate::types::item_name;

pub const CURSOR: &str = "peak_cursor_";

/// Where the cursor is, which decides what else an editor can offer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
  /// The checker did not reach the cursor.
  #[default]
  Unknown,
  /// The start of an expression.
  Value,
  /// The variable of an assignment.
  Variable,
  Type,
  /// An interface, as in `<T: Display>`.
  Interface,
  /// After a dot, the field of a literal or the variant of a pattern.
  Member,
  /// Between the braces of an import.
  Import,
}

/// What can go at the cursor. The names have no place of their own.
#[derive(Debug, Default)]
pub struct Offers {
  pub place: Place,
  pub notes: Vec<Note>,
}

/// A name that is not in the text.
pub(crate) fn shown(text: &str) -> Name {
  Name { text: Text::from(text), span: Span::default(), after: Span::default() }
}

fn is_type(item: &Item) -> bool {
  matches!(item.kind, ItemKind::Type(_) | ItemKind::Alias { .. })
}

impl<'t> Checker<'t> {
  /// Only the first time, because a body can be checked more than once.
  pub(crate) fn at_cursor(&self, name: &Name) -> bool {
    self.notes.is_some() && &*name.text == CURSOR && self.offers.borrow().place == Place::Unknown
  }

  /// Keeps the notes that `write` makes as what can go at the cursor. The
  /// first of two with the same name hides the other.
  fn offer(&self, place: Place, write: impl FnOnce(&Self)) {
    let Some(notes) = &self.notes else { return };
    let saved = notes.take();
    write(self);
    let mut offered = notes.replace(saved);
    let mut seen = HashSet::new();
    offered.retain(|note| &*note.name != CURSOR && !note.name.is_empty() && seen.insert(note.name.clone()));
    self.offers.replace(Offers { place, notes: offered });
  }

  pub(crate) fn offer_values(&self, place: Place) {
    self.offer(place, |checker| {
      checker.note_variables();
      if place != Place::Variable {
        checker.note_functions();
        checker.scope.iter().for_each(|entry| checker.note_type(&shown(&entry.name)));
        checker.note_types(is_type);
      }
    });
  }

  pub(crate) fn offer_types(&self) {
    self.offer(Place::Type, |checker| {
      checker.scope.iter().for_each(|entry| checker.note_type(&shown(&entry.name)));
      checker.note_types(is_type);
    });
  }

  pub(crate) fn offer_interfaces(&self) {
    self.offer(Place::Interface, Self::note_interfaces);
  }

  /// The first name of an impl: a type, or an interface before `for`.
  pub(crate) fn offer_targets(&self, only_types: bool) {
    self.offer(Place::Type, |checker| {
      checker.note_types(is_type);
      if !only_types {
        checker.note_interfaces();
      }
    });
  }

  fn note_interfaces(&self) {
    let wanted = |item: &Item| matches!(item.kind, ItemKind::Interface { .. });
    self.note_types(wanted);
    let prelude = self.tree.scripts.get(self.tree.prelude).into_iter().flat_map(|script| &script.items);
    let names = prelude.filter(|item| item.exported && wanted(item)).filter_map(item_name);
    names.for_each(|name| self.note_type(&shown(&name.text)));
  }

  pub(crate) fn offer_exports(&self, module: u32) {
    let items = self.tree.scripts.get(module as usize).into_iter().flat_map(|script| &script.items);
    self.offer(Place::Import, |checker| {
      for item in items.filter(|item| item.exported) {
        let names: Vec<&str> = match &item.kind {
          ItemKind::Import(import) => {
            let names = import.names.iter().map(|name| &*name.local.text);
            names.filter(|name| macro_part(name).is_none()).collect()
          }
          _ => exported_name(item).into_iter().collect(),
        };
        for name in names {
          checker.note_export(module, name, &shown(name));
        }
      }
    });
  }

  /// Names that the language gives, such as the ones of `std/io`.
  pub(crate) fn offer_given(
    &self,
    place: Place,
    owner: &'static str,
    meaning: Meaning,
    given: &[(&str, &str)],
  ) {
    self.offer(place, |checker| {
      for (name, detail) in given {
        checker.note_given(&shown(name), owner, meaning, || (*detail).to_owned());
      }
    });
  }

  /// What can follow the dot after a value.
  pub(crate) fn offer_members(&mut self, ty: Type) -> Result<()> {
    let methods = self.usable_methods(ty, true)?;
    let list = if self.is_list(ty) { self.list_results(ty)? } else { Vec::new() };
    let copy = match self.is_readonly_list(ty) {
      true => self.layout(ty),
      false => self.readonly_type(ty, Span::default())?,
    };
    let freezes = copy != ty && self.unfreezable(copy, &mut HashSet::new())?.is_none();
    self.offer(Place::Member, |checker| {
      if checker.is_struct(ty) {
        checker.note_members(ty, &[]);
      }
      methods.iter().for_each(|&(function, ref name)| checker.note_function(&shown(name), function));
      let element = if checker.is_list(ty) { checker.payload_type(ty, 0) } else { types::EMPTY };
      for (index, result) in list {
        let method = &LIST_METHODS[index];
        checker.note_list_method(method, element, result, &shown(method.name));
      }
      if freezes {
        checker.note_copy(&shown(COPIES[usize::from(checker.is_readonly_list(ty))]), ty, copy);
      }
      if ty == types::TEXT {
        TEXT_METHODS.iter().for_each(|method| checker.note_text_method(&shown(method.name), method));
      }
      if checker.kind(ty) == Some(Kind::Task) {
        checker.note_task_methods(ty);
      }
      if checker.is_failure(ty) {
        checker.note_failure_method(&shown("or_else"), ty);
      }
      if checker.kind(ty) == Some(Kind::Option) {
        checker.note_failure_method(&shown("ok_or"), ty);
      }
    });
    Ok(())
  }

  /// What can follow the dot after the name of a type.
  pub(crate) fn offer_statics(&mut self, ty: Type) -> Result<()> {
    let methods = self.usable_methods(ty, false)?;
    self.offer(Place::Member, |checker| {
      if checker.is_enum(ty) {
        checker.note_members(ty, &[]);
      }
      if number::is_number(ty) {
        let limits: &[&str] =
          if number::is_integer(ty) { &["parse", "min", "max", "wrap"] } else { &["parse"] };
        limits.iter().for_each(|name| checker.note_limit(&shown(name), ty));
      }
      methods.iter().for_each(|&(function, ref name)| checker.note_function(&shown(name), function));
    });
    Ok(())
  }

  /// The fields or the variants of a type.
  pub(crate) fn offer_fields(&self, ty: Type, given: &[FieldValue]) {
    self.offer(Place::Member, |checker| checker.note_members(ty, given));
  }

  fn note_members(&self, ty: Type, given: &[FieldValue]) {
    let inside = self.inside_impl(ty);
    for (index, member) in self.members(ty).iter().enumerate() {
      let Some(name) = &member.name else { continue };
      if self.is_tuple(ty) {
        self.note(&shown(&index.to_string()), None, Meaning::Field, || self.type_text(member.payload));
      } else if (inside || !member.restricted) && given.iter().all(|value| value.name.text != *name) {
        self.note_member(&shown(name), ty, index);
      }
    }
  }

  /// The methods for a value of the type, or the ones to call on the type.
  fn usable_methods(&mut self, ty: Type, bound: bool) -> Result<Vec<(FunctionId, Text)>> {
    let owner = self.method_owner(ty);
    let mut interfaces: Vec<(InterfaceId, bool)> = Vec::new();
    // `EMPTY` for the impls of the type.
    let mut owners = Vec::new();
    if self.has_kind(owner, Kind::Parameter) {
      let limits = self.parameter_bounds(self.layout(owner)).and_then(|list| self.bound_lists.get(list));
      interfaces.extend(limits.into_iter().flatten().map(|limit| (limit.interface, true)));
      if self.is_readonly(owner) {
        interfaces.retain(|&(interface, _)| self.keeps_this(interface));
      }
    } else {
      owners.push((types::EMPTY, true));
      for interface in 0..self.interfaces.len() {
        let inherits = self.declared_methods(interface).iter().any(|method| !method.is_required);
        if inherits && self.find_implementation(owner, interface, false)?.is_some() {
          interfaces.push((interface, false));
        }
      }
    }
    owners.extend(interfaces.iter().map(|&(id, required)| (self.interfaces[id].this, required)));
    let mut found = Vec::new();
    for (this, required) in owners {
      for (id, function) in self.functions.iter().enumerate() {
        let Some(node) = function.node.filter(|node| !node.is_default) else { continue };
        let own = this == types::EMPTY && self.method_from(id as FunctionId, owner).is_some();
        let usable = own || (function.owner == this && this != types::EMPTY && function.origin.is_none());
        let known = (required || !node.is_required) && self.can_call(id as FunctionId, owner);
        if usable && known && function.receiver == bound {
          found.push((id as FunctionId, function.name.clone()));
        }
      }
    }
    if bound && !self.has_kind(owner, Kind::Parameter) {
      let prelude: &[&str] = if self.is_list(owner) { &LIST_FUNCTIONS } else { &[] };
      let text = !self.is_list(owner) && owner <= types::VOID && owner != types::VOID && owner != types::TEXT;
      let readonly = self.is_readonly_list(owner);
      let prelude = prelude.iter().filter(|name| !(readonly && CHANGES.contains(name)));
      for name in prelude.chain(text.then_some(&"to_string")) {
        found.extend(self.find_prelude(name).map(|function| (function, Text::from(*name))));
      }
    }
    Ok(found)
  }

  /// The methods of a list that its elements allow, and what they return.
  fn list_results(&mut self, ty: Type) -> Result<Vec<(usize, Type)>> {
    let element = self.payload_type(ty, 0);
    let array = matches!(self.kind(ty), Some(Kind::Array { .. }));
    let mut found = Vec::new();
    for (index, method) in LIST_METHODS.iter().enumerate() {
      let name = shown(method.name);
      let changes = self.is_readonly_list(ty) && CHANGES.contains(&method.name);
      let usable = !(array && method.resizes)
        && !changes
        && (valid_element(method.rule, element) || self.require_element(method.rule, element, &name).is_ok());
      if usable {
        found.push((index, self.list_result(method.result, ty, element, &name)?));
      }
    }
    Ok(found)
  }

  /// The closest ones first, because they hide the others.
  fn note_variables(&self) {
    for (at, local) in self.locals.iter().enumerate().rev() {
      if local.module == self.module {
        self.note_local(&shown(&local.name), at);
      }
    }
    if self.active.is_some() {
      for (id, variable) in self.variables.iter().enumerate().rev() {
        if variable.module == self.module {
          self.note_global(&shown(&variable.name), id as u32);
        }
      }
    }
    for import in self.imports_here() {
      if let Some(id) = self.imported_variable(import) {
        self.note_global(&shown(&import.local), id);
      }
    }
  }

  fn imports_here(&self) -> &[Import] {
    let Module::File(file) = self.module else { return &[] };
    self.imports.get(file as usize).map_or(&[], |imports| imports)
  }

  fn imported_variable(&self, import: &Import) -> Option<u32> {
    let found = self.variables.iter().rposition(|variable| {
      variable.module == import.module && variable.exported && variable.name == import.name
    });
    found.map(|id| id as u32)
  }

  fn note_functions(&self) {
    for (id, function) in self.functions.iter().enumerate() {
      let written = macro_part(&function.name).is_none();
      let declared =
        written && function.node.is_some_and(|node| !node.is_default) && function.origin.is_none();
      if declared && function.owner == types::EMPTY && function.module == self.module {
        self.note_function(&shown(&function.name), id as FunctionId);
      }
    }
    self.note(&shown("console"), None, Meaning::Variable, String::new);
    for import in self.imports_here().iter().filter(|import| macro_part(&import.local).is_none()) {
      if import.module == Module::Builtin && &*import.local != "console" {
        self.note(&shown(&import.local), None, Meaning::Variable, String::new);
      } else if let Some(function) = self.find_function(types::EMPTY, &import.local) {
        self.note_function(&shown(&import.local), function);
      }
    }
  }

  fn note_types(&self, wanted: fn(&Item) -> bool) {
    let Module::File(file) = self.module else { return };
    let items = self.tree.scripts.get(file as usize).into_iter().flat_map(|script| &script.items);
    for name in items.filter(|item| wanted(item)).filter_map(item_name) {
      self.note_type(&shown(&name.text));
    }
    for import in self.imports_here() {
      if let Module::File(home) = import.module
        && let Export::Found(found) = find_export(self.tree, home, &import.name)
        && wanted(found.item)
      {
        self.note_type(&shown(&import.local));
      }
    }
  }
}
