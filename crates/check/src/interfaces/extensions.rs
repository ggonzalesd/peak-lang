//! Methods that an impl adds to a type of another file. A file sees its own
//! ones, and the exported ones of the files that it takes with `import "path";`.

use peak_bytecode::number::is_number;
use peak_bytecode::program::{Type, types};
use peak_bytecode::text::TEXT_METHODS;
use peak_ir::FunctionId;
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Import, Item, ItemKind, Module, Name, Script, Tree};

use crate::base::error;
use crate::lists::is_list_method;
use crate::state::{Checker, ImplId, Kind};

const NUMBER_FUNCTIONS: [&str; 4] = ["parse", "min", "max", "wrap"];

/// For each module, the ones that it imports in some number of steps, and itself.
pub(crate) fn reachable_modules(tree: &Tree) -> Vec<Vec<bool>> {
  let mut result: Vec<Vec<bool>> = Vec::with_capacity(tree.scripts.len());
  for (module, script) in tree.scripts.iter().enumerate() {
    let mut reached = vec![false; module + 1];
    reached[module] = true;
    for item in &script.items {
      let ItemKind::Import(import) = &item.kind else { continue };
      let Module::File(source) = import.module else { continue };
      // The imported modules come first.
      for (place, &theirs) in reached.iter_mut().zip(result.get(source as usize).into_iter().flatten()) {
        *place |= theirs;
      }
    }
    result.push(reached);
  }
  result
}

/// For each module, the ones whose exported impls come with an `import "path";`
/// of it: itself and the ones that it passes on with `export import`.
pub(crate) fn given_modules(tree: &Tree) -> Vec<Vec<u32>> {
  let mut result: Vec<Vec<u32>> = Vec::with_capacity(tree.scripts.len());
  for (module, script) in tree.scripts.iter().enumerate() {
    let mut given = vec![module as u32];
    for import in script.items.iter().filter(|item| item.exported).filter_map(whole_import) {
      let Module::File(source) = import.module else { continue };
      given.extend(result.get(source as usize).into_iter().flatten());
    }
    result.push(given);
  }
  result
}

/// An import that brings impls and no names.
pub(crate) fn whole_import(item: &Item) -> Option<&Import> {
  match &item.kind {
    ItemKind::Import(import) if import.only_impls => Some(import),
    _ => None,
  }
}

fn package(script: &Script) -> &str {
  if script.library.is_some() { "std" } else { &script.package }
}

impl<'t> Checker<'t> {
  /// The impl adds methods to a type of another file.
  pub(crate) fn is_extension(&self, function: FunctionId) -> bool {
    self.function(function).implementation.is_some_and(|id| self.implementations[id].extension)
  }

  fn reaches(&self, from: Module, to: Module) -> bool {
    let Module::File(target) = to else { return true };
    let Module::File(from) = from else { return false };
    let found = self.reachable.get(from as usize).and_then(|reached| reached.get(target as usize));
    target as usize == self.tree.prelude || found.is_some_and(|&reached| reached)
  }

  fn same_package(&self, left: Module, right: Module) -> bool {
    let of = |module: Module| match module {
      Module::File(file) => self.tree.scripts.get(file as usize).map(package),
      Module::Builtin => None,
    };
    of(left).is_some_and(|name| of(right) == Some(name))
  }

  /// The package of the file that runs.
  pub(crate) fn in_program(&self, module: Module) -> bool {
    // The prelude goes after it, unless something imported it before.
    let last = self.tree.scripts.len().saturating_sub(1);
    let main = if self.tree.prelude == last { last.saturating_sub(1) } else { last };
    self.same_package(module, Module::File(main as u32))
  }

  fn is_exported_impl(&self, function: FunctionId) -> bool {
    let item = self.function(function).implementation.and_then(|id| self.implementations[id].item);
    item.is_some_and(|item| item.exported)
  }

  /// The import of a file that brings the impls of a module.
  fn bringing_import(&self, file: u32, module: u32) -> Option<&'t Import> {
    let script = self.tree.scripts.get(file as usize)?;
    script.items.iter().filter_map(whole_import).find(|import| {
      let Module::File(source) = import.module else { return false };
      self.given.get(source as usize).is_some_and(|given| given.contains(&module))
    })
  }

  fn sees_extension(&self, from: Module, function: FunctionId) -> bool {
    let home = self.function(function).module;
    let (Module::File(file), Module::File(module)) = (from, home) else { return from == home };
    file == module || (self.is_exported_impl(function) && self.bringing_import(file, module).is_some())
  }

  /// The code being checked can use the method.
  pub(crate) fn sees_method(&self, function: FunctionId) -> bool {
    !self.is_extension(function) || self.sees_extension(self.module, function)
  }

  /// Where a file begins to see the extension and also something else: the
  /// method if the file declares it, or else the import that brings it.
  fn meeting(&self, extension: FunctionId, name: &Name, other: impl Fn(Module) -> bool) -> Option<Span> {
    let home = self.function(extension).module;
    if other(home) {
      return Some(name.span);
    }
    let Module::File(module) = home else { return None };
    let files = (0..self.tree.scripts.len() as u32).filter(|&file| {
      file != module && self.sees_extension(Module::File(file), extension) && other(Module::File(file))
    });
    { files }.find_map(|file| self.bringing_import(file, module)).map(|import| import.path.span)
  }

  /// Peak never chooses between a method of the type and one that a package
  /// adds, or between two that packages add.
  pub(crate) fn check_extension(&mut self, implementation: ImplId) {
    for id in 0..self.next_function() {
      let function = self.function(id);
      let Some(node) = function.node else { continue };
      if function.implementation != Some(implementation) || function.origin.is_some() || node.is_default {
        continue;
      }
      self.attempt(|checker| checker.check_extension_method(id, implementation, &node.name));
    }
  }

  fn check_extension_method(&mut self, id: FunctionId, implementation: ImplId, name: &Name) -> Result<()> {
    let target = self.implementations[implementation].target;
    let shown = self.type_text(target);
    let shown = clip(&shown, 80);
    if self.has_language_method(id, target)? {
      return Err(error(name.span, "C324", format!("'{shown}' already has a method '{}'", name.text)));
    }
    for other in 0..self.next_function() {
      let found = self.function(other);
      let (extension, module) = (self.is_extension(other), found.module);
      let interface = self.implementation_of(found.implementation);
      let interface = interface.and_then(|id| self.implementations[id].interface);
      if other == id
        || found.origin.is_some()
        || found.name != name.text
        || found.owner == types::EMPTY
        || interface.is_some()
        || !self.overlap(found.owner, target)
      {
        continue;
      }
      let place = match extension {
        // Only one of the two has the error.
        true if other > id => None,
        true => self.meeting(id, name, |file| self.sees_extension(file, other)),
        false => self.meeting(id, name, |file| self.reaches(file, module)),
      };
      if let Some(place) = place {
        let text = self.type_text(self.function(other).owner);
        let message = format!("'{}' already has a method '{}'", clip(&text, 80), name.text);
        return Err(error(place, "C324", message));
      }
    }
    self.check_extension_interfaces(id, target, name)
  }

  fn check_extension_interfaces(&self, id: FunctionId, target: Type, name: &Name) -> Result<()> {
    for other in &self.implementations {
      let Some(interface) = other.interface else { continue };
      let module = self.interfaces[interface].module;
      if self.find_function(self.interfaces[interface].this, &name.text).is_some()
        && self.overlap(other.target, target)
        && let Some(place) = self.meeting(id, name, |file| self.reaches(file, module))
      {
        let text = self.type_text(other.target);
        let message = format!(
          "'{}' already gets '{}' from the interface '{}'",
          clip(&text, 80),
          name.text,
          self.interface_name(interface)
        );
        return Err(error(place, "C324", message));
      }
    }
    Ok(())
  }

  /// The language gives the method to the type, without any impl.
  fn has_language_method(&mut self, id: FunctionId, target: Type) -> Result<bool> {
    let name = self.function(id).name.clone();
    let name = &*name;
    if (self.is_list(target) && is_list_method(name))
      || (target == types::TEXT && TEXT_METHODS.iter().any(|method| method.name == name))
      || (is_number(target) && !self.function(id).receiver && NUMBER_FUNCTIONS.contains(&name))
      || (self.is_failure(target) && name == "or_else")
      || (self.kind(target) == Some(Kind::Option) && name == "ok_or")
      || (self.kind(target) == Some(Kind::Task) && matches!(name, "cancel" | "detach"))
    {
      return Ok(true);
    }
    for interface in 0..self.interfaces.len() {
      if self.interfaces[interface].module == self.prelude()
        && self.find_function(self.interfaces[interface].this, name).is_some()
        && self.builtin_arguments(target, interface)?.is_some()
      {
        return Ok(true);
      }
    }
    Ok(false)
  }

  /// The type has the method, but in a file of this package that the code does
  /// not import.
  pub(crate) fn unseen_method(&self, owner: Type, name: &str) -> Option<String> {
    if self.has_kind(owner, Kind::Parameter) {
      return None;
    }
    let found = (0..self.next_function()).find(|&id| {
      let function = self.function(id);
      function.origin.is_none()
        && *function.name == *name
        && self.is_extension(id)
        && self.same_package(self.module, function.module)
        && self.matched_method(id, owner).is_some()
    })?;
    let file = self.function(found).node?.name.span.file as usize;
    let file = clip(self.tree.files.get(file)?, 120);
    let owner = self.type_text(owner);
    if !self.is_exported_impl(found) {
      return Some(format!(
        "The impl with the method '{name}' is private. Write 'export' before it in '{file}'"
      ));
    }
    Some(format!("Import '{file}' to use the method '{name}' that it adds to '{}'", clip(&owner, 80)))
  }

  /// A private method is only for the methods of the same type in its file.
  pub(crate) fn can_call(&self, function: FunctionId, owner: Type) -> bool {
    let found = self.function(function);
    !found.restricted
      || match self.is_extension(function) {
        true => self
          .active()
          .is_some_and(|active| active.module == found.module && self.is_same_type(active.owner, owner)),
        false => self.inside_impl(owner),
      }
  }

  /// The type of the impl of a method, or another version of it.
  pub(crate) fn is_same_type(&self, current: Type, owner: Type) -> bool {
    if owner < types::FIRST_ENUM || current < types::FIRST_ENUM {
      return current == owner && current != types::EMPTY;
    }
    let (generic, family) = (self.definition(owner).generic, self.family(owner));
    let (ours, theirs) = (self.definition(current).generic, self.family(current));
    self.layout(current) == self.layout(owner)
      || (generic.is_some() && ours == generic)
      || (family.is_some() && family == theirs)
  }
}
