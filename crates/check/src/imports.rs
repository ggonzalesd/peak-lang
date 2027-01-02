//! Names that come from other files.

use peak_source::{Result, clip};
use peak_syntax::ast::{Binding, Import, Item, ItemKind, Module, Name, Script, Statement, StatementKind};
use peak_syntax::{Export, declares, find_export};

use crate::base::{error, internal};
use crate::notes::{Meaning, macro_part};
use crate::offers::Place;
use crate::state::{Checker, Import as Imported};
use crate::suggest::did_you_mean;
use crate::types::item_name;

impl<'t> Checker<'t> {
  pub(crate) fn find_import(&self, name: &str) -> Option<Imported> {
    let Module::File(file) = self.module else { return None };
    self.imports.get(file as usize)?.iter().find(|import| &*import.local == name).cloned()
  }

  pub(crate) fn reject_imported(&self, name: &Name) -> Result<()> {
    if self.find_import(&name.text).is_some() || self.is_space(&name.text) {
      let message = format!("'{}' is already imported", name.text);
      return Err(error(name.span, "C202", message));
    }
    Ok(())
  }

  pub(crate) fn import_names(&mut self, script: &'t Script, item: usize) {
    let found = &script.items[item];
    let ItemKind::Import(source) = &found.kind else { return };
    if source.only_impls {
      self.attempt(|checker| checker.check_whole_import(source));
    }
    if let Some(space) = &source.space {
      self.attempt(|checker| checker.check_space(script, space));
    }
    for (index, imported) in source.names.iter().enumerate() {
      // The error of the macro explains it.
      if macro_part(&imported.local.text).is_some()
        && (self.find_import(&imported.local.text).is_some() || is_exported_twice(script, item, index))
      {
        continue;
      }
      if self.attempt(|checker| checker.import_name(script, item, source, index)).is_none() {
        self.problems.names.push(imported.local.text.clone());
      }
    }
  }

  /// An import for nothing is a mistake, unless it runs the code of the file.
  fn check_whole_import(&self, source: &Import) -> Result<()> {
    let gives = |module: &u32| {
      let script = self.tree.scripts.get(*module as usize);
      let items = script.map_or(&[][..], |script| &script.items);
      // Only its own module can import it, for the methods of a type of another file.
      let is_part =
        script.and_then(|script| script.library.as_deref()).is_some_and(|name| name.ends_with(".peak"));
      let declares = |name: &Name| {
        items.iter().any(|item| matches!(&item.kind, ItemKind::Type(own) if own.name.text == name.text))
      };
      items.iter().any(|item| match &item.kind {
        // The one of an interface for a type of another file changes the program.
        ItemKind::Impl(source) => {
          item.exported || is_part || (source.interface.is_some() && !declares(&source.target))
        }
        ItemKind::Statement(statement) => !matches!(statement.kind, StatementKind::Let(_)),
        _ => false,
      })
    };
    let useful = match source.module {
      Module::File(file) => self.given.get(file as usize).is_none_or(|given| given.iter().any(gives)),
      Module::Builtin => false,
    };
    if useful {
      return Ok(());
    }
    let path = clip(&source.path.text, 150);
    let message = format!("'{path}' exports no impl. For its names, write: import \"{path}\" as name;");
    Err(error(source.path.span, "C308", message))
  }

  fn check_space(&self, script: &Script, space: &Name) -> Result<()> {
    let spaces = script.items.iter().filter_map(|item| match &item.kind {
      ItemKind::Import(import) => import.space.as_ref(),
      _ => None,
    });
    let first = spaces.into_iter().find(|other| other.text == space.text);
    if self.find_import(&space.text).is_some() || first.is_some_and(|first| first.span != space.span) {
      return Err(error(space.span, "C202", format!("Duplicate import '{}'", space.text)));
    }
    Ok(())
  }

  /// The file has a whole module with this name.
  pub(crate) fn is_space(&self, name: &str) -> bool {
    let Module::File(file) = self.module else { return false };
    let items = self.tree.scripts.get(file as usize).into_iter().flat_map(|script| &script.items);
    { items }.any(|item| match &item.kind {
      ItemKind::Import(import) => import.space.as_ref().is_some_and(|space| &*space.text == name),
      _ => false,
    })
  }

  fn import_name(&mut self, script: &'t Script, item: usize, source: &'t Import, index: usize) -> Result<()> {
    let found = &script.items[item];
    let imported = source.names.get(index).ok_or_else(|| internal("an import without the name"))?;
    let (name, local) = (&imported.name, &imported.local);
    let mut import = Imported { local: local.text.clone(), name: name.text.clone(), module: source.module };
    let Module::File(module) = self.module else { return Err(internal("an import without a file")) };
    // `@derive` already knows where its names are.
    if local.text.starts_with('@') {
      let list = self.imports.get_mut(module as usize);
      list.ok_or_else(|| internal("a file without imports"))?.push(import);
      return Ok(());
    }
    match source.module {
      Module::Builtin => {
        if self.at_cursor(name) {
          let names: &[_] = match &*source.path.text {
            "std/console" => &[("console", "")],
            _ => &[("stdin", ""), ("stdout", ""), ("stderr", "")],
          };
          self.offer_given(Place::Import, "io", Meaning::Variable, names);
        }
        check_builtin(&source.path.text, name)?;
      }
      Module::File(file) => match find_export(self.tree, file, &name.text) {
        Export::Found(exported) => {
          import.module = exported.module;
          import.name = exported.name;
          // A variable can have the same name, because a macro and a
          // decorator are not values.
          match exported.item.kind {
            ItemKind::Macro { .. } => import.local = format!("#{}", import.local).into(),
            ItemKind::Decorator { .. } => {
              import.local = format!("@{}", import.local).into();
              import.name = format!("@{}", import.name).into();
            }
            _ => {}
          }
        }
        Export::Missing { hidden } => {
          if self.at_cursor(name) {
            self.offer_exports(file);
          }
          let path = clip(&source.path.text, 150);
          // Nobody can write in the files of a std module.
          let outside = !path.starts_with('.')
            && self.tree.scripts.get(file as usize).is_some_and(|script| script.library.is_some());
          let message = match hidden && !outside {
            true => format!("'{}' is private. Write 'export' before it in '{path}'", name.text),
            false => {
              let items = self.tree.scripts.get(file as usize).into_iter().flat_map(|script| &script.items);
              let hint =
                did_you_mean(&name.text, items.filter(|item| item.exported).filter_map(exported_name));
              format!("Unknown name '{}' in '{path}'{hint}", name.text)
            }
          };
          return Err(error(name.span, "C308", message));
        }
      },
    }
    if found.exported {
      if is_exported_twice(script, item, index) {
        let message = format!("Duplicate export '{}'", local.text);
        return Err(error(local.span, "C202", message));
      }
      return Ok(());
    }
    if self.find_import(&import.local).is_some() || self.is_space(&local.text) {
      let message = format!("Duplicate import '{}'", local.text);
      return Err(error(local.span, "C202", message));
    }
    let list = self.imports.get_mut(module as usize);
    list.ok_or_else(|| internal("a file without imports"))?.push(import);
    Ok(())
  }
}

/// The name that an export declares, if it is only one.
pub(crate) fn exported_name(item: &Item) -> Option<&str> {
  let name = match &item.kind {
    ItemKind::Function(function) if function.name.text.starts_with(['#', '@']) => return None,
    ItemKind::Function(function) if function.owner.is_none() => &function.name,
    ItemKind::Statement(Statement { kind: StatementKind::Let(declared), .. }) => match &declared.binding {
      Binding::One(name) => name,
      Binding::Tuple(..) | Binding::Fields(..) => return None,
    },
    _ => item_name(item)?,
  };
  Some(&name.text)
}

pub(crate) fn builtin_module(name: &str) -> Option<&'static str> {
  match name {
    "console" => Some("std/console"),
    "stdin" | "stdout" | "stderr" => Some("std/io"),
    _ => None,
  }
}

pub(crate) fn check_builtin(path: &str, name: &Name) -> Result<()> {
  let Some(module) = builtin_module(&name.text) else {
    return Err(error(name.span, "C201", format!("Unknown import '{}'", name.text)));
  };
  if path != module {
    let message = format!("'{}' belongs to '{module}'", name.text);
    return Err(error(name.span, "C203", message));
  }
  Ok(())
}

/// Whether another export of the file has the name at `index` of the item.
pub(crate) fn is_exported_twice(script: &Script, item: usize, index: usize) -> bool {
  let names = |found: &Item| match &found.kind {
    ItemKind::Import(import) => Some(import.names.len()),
    _ => None,
  };
  let local = |found: &Item, at: usize| match &found.kind {
    ItemKind::Import(import) => import.names.get(at).map(|name| name.local.text.clone()),
    _ => None,
  };
  let Some(name) = script.items.get(item).and_then(|found| local(found, index)) else {
    return false;
  };
  script.items.iter().enumerate().any(|(i, other)| match names(other) {
    Some(count) => {
      other.exported
        && (0..count).any(|j| (i != item || j != index) && local(other, j).as_ref() == Some(&name))
    }
    None => other.exported && declares(other, &name),
  })
}
