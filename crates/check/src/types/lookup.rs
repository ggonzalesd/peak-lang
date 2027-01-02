//! Finds types, aliases, interfaces and members by name.

use std::rc::Rc;

use peak_bytecode::number;
use peak_bytecode::program::{Type, types};
use peak_source::Result;
use peak_syntax::ast::{FunctionNode, Item, ItemKind, Module, Name, TypeParameter};

use crate::base::{error, internal};
use crate::state::{Checker, GenericId, InterfaceId, Kind, Progress};

/// The name of a declaration. An impl has the one of its target.
pub(crate) fn item_name(item: &Item) -> Option<&Name> {
  match &item.kind {
    ItemKind::Type(definition) => Some(&definition.name),
    ItemKind::Alias { name, .. }
    | ItemKind::Interface { name, .. }
    | ItemKind::Macro { name, .. }
    | ItemKind::Decorator { name, .. } => Some(name),
    ItemKind::Function(function) => Some(&function.name),
    ItemKind::Impl(implementation) => Some(&implementation.target),
    ItemKind::Import(_) | ItemKind::Statement(_) | ItemKind::Derive { .. } => None,
  }
}

pub(crate) fn item_generics(item: &Item) -> &[TypeParameter] {
  match &item.kind {
    ItemKind::Type(definition) => &definition.generics,
    ItemKind::Alias { generics, .. } | ItemKind::Interface { generics, .. } => generics,
    ItemKind::Impl(implementation) => &implementation.generics,
    ItemKind::Function(function) => &function.generics,
    ItemKind::Import(_)
    | ItemKind::Statement(_)
    | ItemKind::Macro { .. }
    | ItemKind::Derive { .. }
    | ItemKind::Decorator { .. } => &[],
  }
}

pub(crate) fn named(item: &Item, name: &str) -> bool {
  item_name(item).is_some_and(|found| &*found.text == name)
}

pub(crate) fn is_reserved(name: &str) -> bool {
  matches!(name, "bool" | "string" | "void" | "Option" | "Result" | "Self")
    || number::from_name(name) != types::EMPTY
}

impl<'t> Checker<'t> {
  /// The module that every file knows.
  pub(crate) fn prelude(&self) -> Module {
    Module::File(self.tree.prelude as u32)
  }

  /// The home of a name and the name that it has there.
  pub(crate) fn home_of<'n>(&self, name: &'n str) -> (Module, std::borrow::Cow<'n, str>) {
    match self.find_import(name) {
      Some(import) => (import.module, import.name.to_string().into()),
      None => (self.module, name.into()),
    }
  }

  pub(crate) fn declared_methods(&self, interface: InterfaceId) -> &'t [Rc<FunctionNode>] {
    let item: &'t Item = self.interfaces[interface].item;
    match &item.kind {
      ItemKind::Interface { methods, .. } => methods,
      _ => &[],
    }
  }

  pub(crate) fn interface_name(&self, interface: InterfaceId) -> &'t str {
    let item: &'t Item = self.interfaces[interface].item;
    item_name(item).map_or("", |name| &name.text)
  }

  pub(crate) fn find_alias(&self, name: &str, home: Module) -> Option<usize> {
    self.aliases.iter().position(|alias| alias.module == home && &*alias.name.text == name)
  }

  pub(crate) fn resolve_alias(&mut self, alias: usize) -> Result<Type> {
    let found = &self.aliases[alias];
    let (name, node, module) = (found.name, found.node, found.module);
    match found.progress {
      Progress::Resolved(ty) => Ok(ty),
      Progress::Resolving => Err(error(name.span, "C287", format!("Type '{}' refers to itself", name.text))),
      Progress::Pending => {
        self.aliases[alias].progress = Progress::Resolving;
        let outer = std::mem::replace(&mut self.module, module);
        let ty = self.value_annotation(node)?;
        self.module = outer;
        self.aliases[alias].progress = Progress::Resolved(ty);
        Ok(ty)
      }
    }
  }

  pub(crate) fn find_generic(&self, name: &str) -> Option<GenericId> {
    let (home, name) = self.home_of(name);
    let find =
      |home| self.generics.iter().position(|generic| generic.module == home && named(generic.item, &name));
    // Every file knows these, as it knows Option.
    let known = matches!(&*name, "Generator" | "AsyncGenerator");
    find(home).or_else(|| find(self.prelude()).filter(|_| known))
  }

  /// `Generator<int, Summary>` is another type than `Generator<int>`.
  pub(crate) fn with_output(&self, generic: GenericId) -> Option<GenericId> {
    let found = &self.generics[generic];
    let name = match found.module == self.prelude() {
      true if named(found.item, "Generator") => "GeneratorOutput",
      true if named(found.item, "AsyncGenerator") => "AsyncGeneratorOutput",
      _ => return None,
    };
    self.generics.iter().position(|generic| generic.module == found.module && named(generic.item, name))
  }

  pub(crate) fn interface_in(&self, home: Module, name: &str) -> Option<InterfaceId> {
    self.interfaces.iter().position(|interface| interface.module == home && named(interface.item, name))
  }

  pub(crate) fn is_standard(&self, interface: InterfaceId, name: &str) -> bool {
    let found = &self.interfaces[interface];
    found.module == self.prelude() && named(found.item, name)
  }

  /// An impl does not write the type that its method returns.
  pub(crate) fn has_output(&self, interface: InterfaceId) -> bool {
    let found = &self.interfaces[interface];
    found.module == self.prelude() && found.scope.last().is_some_and(|entry| &*entry.name == "Output")
  }

  pub(crate) fn find_interface(&self, name: &str) -> Option<InterfaceId> {
    let imported = self.find_import(name).is_some();
    let (home, name) = self.home_of(name);
    let found = self.interface_in(home, &name);
    // Every file knows the prelude, but can use its names for other things.
    match found {
      None if !imported => self.interface_in(self.prelude(), &name),
      _ => found,
    }
  }

  fn type_in(&self, module: Module, name: &str) -> Option<usize> {
    self.types.iter().position(|definition| {
      definition.name.as_deref() == Some(name)
        && definition.module == module
        && !matches!(definition.kind, Kind::Option | Kind::Result | Kind::Parameter)
        && definition.generic.is_none()
    })
  }

  /// The file declares or imports a type or an interface with this name.
  pub(crate) fn is_type_name(&self, name: &str) -> bool {
    let (home, name) = self.home_of(name);
    self.type_in(home, &name).is_some()
      || self.find_alias(&name, home).is_some()
      || self.interface_in(home, &name).is_some()
      || self.generics.iter().any(|generic| generic.module == home && named(generic.item, &name))
  }

  /// `EMPTY` if no struct, enum or alias has the name.
  pub(crate) fn named_type(&mut self, name: &Name) -> Result<Type> {
    self.note_type(name);
    if let Some(entry) = self.scope.iter().find(|entry| entry.name == name.text) {
      return Ok(entry.ty);
    }
    if &*name.text == "Self" {
      return match self.active() {
        Some(function) if function.owner != types::EMPTY => Ok(function.owner),
        _ => Err(error(name.span, "C266", "'Self' requires an enclosing impl")),
      };
    }
    let (home, text) = self.home_of(&name.text);
    // A program can use the names of the standard types for its own.
    let found = [home, Module::Builtin].into_iter().find_map(|module| self.type_in(module, &text));
    if let Some(index) = found {
      return Ok(types::FIRST_ENUM + index as Type);
    }
    match self.find_alias(&text, home) {
      Some(alias) => self.resolve_alias(alias),
      None => Ok(types::EMPTY),
    }
  }

  pub(crate) fn inside_impl(&self, owner: Type) -> bool {
    let Some(function) = self.active() else { return false };
    let current = function.owner;
    // An impl can be in another file than its type.
    let home = owner < types::FIRST_ENUM || {
      let module = self.definition(owner).module;
      function.module == module || self.same_std_module(function.module, module)
    };
    home && self.is_same_type(current, owner)
  }

  pub(crate) fn find_member(&self, ty: Type, name: &str) -> Option<usize> {
    if ty < types::FIRST_ENUM {
      return None;
    }
    self.members(ty).iter().position(|member| member.name.as_deref() == Some(name))
  }

  pub(crate) fn member_index(&self, ty: Type, name: &Name) -> Result<usize> {
    if ty < types::FIRST_ENUM {
      return Err(internal("a member of a type without members"));
    }
    if self.at_cursor(name) {
      self.offer_fields(ty, &[]);
    }
    let owner = self.definition(ty);
    let label = owner.name.as_deref().unwrap_or("");
    let message = match self.find_member(ty, &name.text) {
      Some(index) => {
        if !self.members(ty)[index].restricted || self.inside_impl(ty) {
          self.note_member(name, ty, index);
          return Ok(index);
        }
        ("C267", format!("Field '{}' is private to '{label}'", name.text))
      }
      None if owner.kind != Kind::Record => ("C233", {
        let hint = self.similar_member(ty, &name.text);
        format!("Unknown variant '{}' of '{label}'{hint}", name.text)
      }),
      None if owner.name.is_none() => ("C251", {
        let kind = if owner.is_record { "record" } else { "struct" };
        format!("Unknown field '{}' of anonymous {kind}{}", name.text, self.similar_member(ty, &name.text))
      }),
      None => ("C251", {
        format!("Unknown field '{}' of '{label}'{}", name.text, self.similar_member(ty, &name.text))
      }),
    };
    Err(error(name.span, message.0, message.1))
  }
}
