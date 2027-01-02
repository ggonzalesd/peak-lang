//! Declares the structs, enums, aliases and interfaces of every file.

use std::rc::Rc;

use peak_bytecode::program::{MAX_MEMBERS, Type, types};
use peak_source::{Result, Span};
use peak_syntax::ast::{Item, ItemKind, Module, Name, TypeItem};

use crate::base::{error, internal};
use crate::state::{
  Alias, Bound, Checker, Definition, Generic, Interface, Kind, Progress, Scope, ScopeEntry, Variant,
};
use crate::types::{is_reserved, item_generics, item_name, plain_definition};

impl<'t> Checker<'t> {
  pub(crate) fn reserve_name(&mut self, name: &Name) -> Result<()> {
    let text: &str = &name.text;
    let taken = is_reserved(text)
      || self.types.iter().any(|definition| {
        // These came later, and a program can have its own.
        let shared = matches!(text, "Exit" | "TaskCancelled" | "TaskError");
        (definition.module == self.module || (definition.module == Module::Builtin && !shared))
          && definition.generic.is_none()
          && definition.kind != Kind::Parameter
          && definition.name.as_deref() == Some(text)
      });
    self.reject_imported(name)?;
    if taken
      || self.find_generic(text).is_some()
      || self.interface_in(self.module, text).is_some()
      || self.find_alias(text, self.module).is_some()
    {
      return Err(error(name.span, "C229", format!("Duplicate type '{text}'")));
    }
    Ok(())
  }

  /// The struct or enum with its names, before the types of its members.
  pub(crate) fn declare_members(&self, item: &'t TypeItem) -> Result<Definition> {
    let kind = if item.is_struct { Kind::Record } else { Kind::Enum };
    let mut members: Vec<Variant> = Vec::with_capacity(item.members.len());
    for member in &item.members {
      let name = &member.name;
      if members.len() == MAX_MEMBERS as usize {
        return Err(error(name.span, "C230", "Too many variants"));
      }
      if members.iter().any(|other| other.name.as_ref() == Some(&name.text)) {
        let (code, what) = if item.is_struct { ("C252", "field") } else { ("C231", "variant") };
        return Err(error(name.span, code, format!("Duplicate {what} '{}'", name.text)));
      }
      members.push(Variant {
        name: Some(name.text.clone()),
        restricted: member.is_private,
        readonly: member.readonly,
        ..Variant::default()
      });
    }
    let mut definition = plain_definition(Some(item.name.text.clone()), kind, members);
    definition.is_record = item.is_record;
    definition.is_extern = item.is_extern;
    definition.is_parallel = item.is_parallel;
    Ok(definition)
  }

  pub(crate) fn declare_type(&mut self, item: &'t Item) -> Result<()> {
    let name = item_name(item).ok_or_else(|| internal("a type without a name"))?;
    self.reserve_name(name)?;
    if let ItemKind::Interface { .. } = item.kind {
      return self.declare_interface(item);
    }
    if !item_generics(item).is_empty() {
      return self.declare_generic(item);
    }
    match &item.kind {
      ItemKind::Alias { name, target, .. } => {
        let alias = Alias { name, node: target, module: self.module, progress: Progress::Pending };
        self.aliases.push(alias);
      }
      ItemKind::Type(definition) => {
        let value = self.declare_members(definition)?;
        self.register_type(value);
      }
      _ => return Err(internal("a declaration that is not a type")),
    }
    Ok(())
  }

  fn declare_interface(&mut self, item: &'t Item) -> Result<()> {
    let this = self.opaque_type("Self".into());
    let bounds = self.bound_lists.len();
    self.bound_lists.push(Vec::new());
    let own: Scope = Rc::new(vec![ScopeEntry {
      name: "Self".into(),
      declared: Default::default(),
      ty: this,
      is_readonly: false,
      is_pack: false,
      bounds,
    }]);
    let scope = self.declare_parameters(&own, item_generics(item))?;
    let arguments = scope.iter().skip(1).map(|entry| entry.ty).collect();
    let interface = self.interfaces.len();
    self.bound_lists[bounds].push(Bound { interface, arguments });
    self.interfaces.push(Interface { item, module: self.module, scope, this });
    Ok(())
  }

  fn declare_generic(&mut self, item: &'t Item) -> Result<()> {
    let scope = self.declare_parameters(&Scope::default(), item_generics(item))?;
    let id = self.generics.len();
    let mut this = None;
    if let ItemKind::Type(definition) = &item.kind {
      let mut value = self.declare_members(definition)?;
      value.generic = Some(id);
      value.arguments = scope.iter().map(|entry| entry.ty).collect();
      value.is_abstract = true;
      value.nesting = 1;
      this = Some(self.register_type(value));
    }
    let held = vec![true; scope.len()];
    self.generics.push(Generic { item, module: self.module, scope, held, this, resolving: false });
    Ok(())
  }

  pub(crate) fn define_type(&mut self, item: &'t TypeItem, this: Type) -> Result<()> {
    for (index, member) in item.members.iter().enumerate() {
      if item.is_struct {
        let node = member.ty.as_ref().ok_or_else(|| internal("a field without a type"))?;
        let payload = self.value_annotation(node)?;
        self.definition_mut(this).members[index].payload = payload;
        continue;
      }
      if member.payload.len() > MAX_MEMBERS as usize {
        return Err(error(member.name.span, "C230", "Too many values"));
      }
      let mut parts = Vec::with_capacity(member.payload.len());
      for node in &member.payload {
        parts.push(self.value_annotation(node)?);
      }
      let payload = match parts.as_slice() {
        [] => types::EMPTY,
        [only] => *only,
        _ => self.tuple_type(&parts),
      };
      let variant = &mut self.definition_mut(this).members[index];
      variant.boxed = parts.len() > 1;
      variant.payload = payload;
      variant.parts = parts;
    }
    Ok(())
  }

  /// The version with unknown types of a generic one.
  pub(crate) fn declared_type(&mut self, item: &'t TypeItem) -> Result<Type> {
    if item.generics.is_empty() {
      return self.named_type(&item.name);
    }
    self
      .find_generic(&item.name.text)
      .and_then(|generic| self.generics[generic].this)
      .ok_or_else(|| internal("a generic type without its unknown version"))
  }

  pub(crate) fn define_types(&mut self) -> Result<()> {
    // Without some type, the errors of the next steps could be false.
    let count = self.problems.count;
    self.declare_all_types();
    self.stop_after(count)?;
    self.resolve_type_bounds();
    self.stop_after(count)?;
    self.find_changing_enums();
    for alias in 0..self.aliases.len() {
      self.attempt(|checker| checker.resolve_alias(alias));
    }
    self.stop_after(count)?;
    for generic in 0..self.generics.len() {
      let item: &'t Item = self.generics[generic].item;
      if let ItemKind::Alias { name, .. } = &item.kind {
        let arguments: Vec<Type> = self.generics[generic].scope.iter().map(|entry| entry.ty).collect();
        self.instantiate_type(generic, &arguments, name.span, true)?;
      }
    }
    self.define_all_types()?;
    self.stop_after(count)?;
    // Boxing a variant registers new types, so the count is not fixed.
    let mut index = 0;
    while index < self.types.len() {
      if self.types[index].kind == Kind::Enum {
        self.enum_depth(types::FIRST_ENUM + index as Type);
      }
      index += 1;
    }
    let mut index = 0;
    while index < self.types.len() {
      if matches!(self.types[index].kind, Kind::Option | Kind::Result)
        && self.enum_depth(types::FIRST_ENUM + index as Type) == 0
      {
        return Err(error(Span::default(), "C238", "Enum nesting limit exceeded"));
      }
      index += 1;
    }
    self.types_ready = true;
    self.complete_views(Span::default())?;
    self.check_finite_types()?;
    self.check_records();
    self.stop_after(count)
  }

  fn declare_all_types(&mut self) {
    let tree = self.tree;
    for (module, script) in tree.scripts.iter().enumerate() {
      self.module = Module::File(module as u32);
      for item in &script.items {
        if matches!(item.kind, ItemKind::Type(_) | ItemKind::Alias { .. } | ItemKind::Interface { .. }) {
          self.attempt(|checker| checker.declare_type(item));
        }
      }
    }
  }

  /// The limits of generic types and interfaces, once every name is known.
  fn resolve_type_bounds(&mut self) {
    for generic in 0..self.generics.len() {
      let found = &self.generics[generic];
      let (item, scope): (&'t Item, _) = (found.item, found.scope.clone());
      self.module = found.module;
      self.attempt(|checker| checker.resolve_bounds(&scope, item_generics(item)));
    }
    for interface in 0..self.interfaces.len() {
      let found = &self.interfaces[interface];
      let (item, scope): (&'t Item, _) = (found.item, found.scope.clone());
      self.module = found.module;
      self.attempt(|checker| checker.resolve_bounds(&scope, item_generics(item)));
    }
  }

  /// An enum that never changes is its own readonly type, and the members of the
  /// others depend on it. So the types are defined once only to know it.
  fn find_changing_enums(&mut self) {
    let (types, aliases, generics) = (self.types.clone(), self.aliases.clone(), self.generics.clone());
    let (problems, notes) = (std::mem::take(&mut self.problems), self.notes.take());
    let (checks, unproved) = (self.bound_checks.len(), self.unproved.len());
    self.scouting = true;
    let defined = self.define_all_types().is_ok();
    self.scouting = false;
    let changing: Vec<bool> = (0..types.len())
      .map(|index| {
        let ty = types::FIRST_ENUM + index as Type;
        defined && self.types[index].kind == Kind::Enum && self.changeable(ty, &mut Vec::new()).is_some()
      })
      .collect();
    let mut generics = generics;
    for generic in &mut generics {
      let Some(this) = generic.this.filter(|_| defined) else { continue };
      generic.held =
        (generic.scope.iter()).map(|entry| self.holds(this, entry.ty, &mut Vec::new())).collect();
    }
    (self.types, self.aliases, self.generics) = (types, aliases, generics);
    (self.problems, self.notes) = (problems, notes);
    self.bound_checks.truncate(checks);
    self.unproved.truncate(unproved);
    for (definition, changes) in self.types.iter_mut().zip(changing) {
      definition.changes = changes;
    }
  }

  fn define_all_types(&mut self) -> Result<()> {
    let tree = self.tree;
    for (module, script) in tree.scripts.iter().enumerate() {
      self.module = Module::File(module as u32);
      for item in &script.items {
        let ItemKind::Type(definition) = &item.kind else { continue };
        if !definition.generics.is_empty() {
          let generic = self.find_generic(&definition.name.text);
          let generic = generic.ok_or_else(|| internal("a generic type that was not declared"))?;
          self.scope = self.generics[generic].scope.clone();
        }
        let this = self.declared_type(definition)?;
        self.attempt(|checker| checker.define_type(definition, this));
        self.scope = Scope::default();
      }
    }
    self.module = Module::File(tree.scripts.len() as u32);
    Ok(())
  }
}
