//! Loads a program: its files, the std modules and what each one exports.

#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use peak_source::{Diagnostic, Loader, OpenError, Result, Source, Span, clip};

use crate::ast::{Import, ImportedName, Item, ItemKind, Module, Name, Script, StatementKind, Text, Tree};
use crate::derive::write_derives;
use crate::error;
use crate::parser::{parse, part_name, scan_imports};

pub fn declares(item: &Item, name: &str) -> bool {
  match &item.kind {
    ItemKind::Type(definition) => &*definition.name.text == name,
    ItemKind::Alias { name: declared, .. }
    | ItemKind::Interface { name: declared, .. }
    | ItemKind::Macro { name: declared, .. }
    | ItemKind::Decorator { name: declared, .. } => &*declared.text == name,
    ItemKind::Function(function) => function.owner.is_none() && &*function.name.text == name,
    ItemKind::Statement(statement) => match &statement.kind {
      StatementKind::Let(declaration) => declaration.binding.declares(name),
      _ => false,
    },
    ItemKind::Import(_) | ItemKind::Impl(_) | ItemKind::Derive { .. } => false,
  }
}

/// The declaration of an export, with the module and name that it has there. A
/// builtin name gives the last import.
#[derive(Debug)]
pub struct Found<'t> {
  pub item: &'t Item,
  pub module: Module,
  pub name: Text,
}

#[derive(Debug)]
pub enum Export<'t> {
  Found(Found<'t>),
  /// Hidden if the module declares the name without exporting it.
  Missing {
    hidden: bool,
  },
}

/// Follows chains of exports from the module to the declaration.
pub fn find_export<'t>(tree: &'t Tree, module: u32, name: &str) -> Export<'t> {
  let mut module = module;
  let mut name = Text::from(name);
  let mut hidden = false;
  loop {
    let Some(script) = tree.scripts.get(module as usize) else {
      return Export::Missing { hidden };
    };
    let mut next = None;
    for item in &script.items {
      if let ItemKind::Import(import) = &item.kind {
        if item.exported
          && let Some(found) = import.names.iter().find(|imported| imported.local.text == name)
        {
          next = Some((item, import.module, found.name.text.clone()));
          break;
        }
      } else if declares(item, &name) {
        if item.exported {
          return Export::Found(Found { item, module: Module::File(module), name });
        }
        hidden = true;
      }
    }
    // Imports have no cycles, so a chain of exports always ends.
    match next {
      Some((_, Module::File(source), original)) => {
        module = source;
        name = original;
      }
      Some((item, Module::Builtin, original)) => {
        return Export::Found(Found { item, module: Module::Builtin, name: original });
      }
      None => return Export::Missing { hidden },
    }
  }
}

/// A file in the order in which it was found. Its shown path is in the tree.
struct File {
  identity: String,
  /// Position in the tree. Absent while it is loading.
  module: Option<u32>,
}

/// The module of a file that cannot be read. No script has it.
const UNREADABLE: u32 = u32::MAX;

/// A program and its errors. With errors, the tree only has the rest.
#[derive(Debug)]
pub struct Loaded {
  pub tree: Tree,
  /// In the order of their files and positions.
  pub problems: Vec<Diagnostic>,
  /// The first file has no syntax errors. Its imports can have problems.
  pub root_is_valid: bool,
}

struct Modules<'l> {
  files: Vec<File>,
  tree: Tree,
  loader: &'l mut dyn Loader,
  problems: Vec<Diagnostic>,
  std: fn(&str) -> Option<&'static str>,
  root_is_valid: bool,
  /// See `Source::open_end`.
  open_end: bool,
}

/// The text of a file, or the error at its first wrong byte.
fn decode(bytes: Vec<u8>, path: &str, file: usize) -> Result<String> {
  if u32::try_from(bytes.len()).is_err() {
    return Err(Diagnostic::new(Span::default(), "C902", "Out of memory").in_file(path));
  }
  String::from_utf8(bytes).map_err(|problem| {
    let offset = problem.utf8_error().valid_up_to();
    let before = problem.as_bytes().get(..offset).unwrap_or_default();
    let line = before.iter().filter(|c| **c == b'\n').count() + 1;
    let column = before.iter().rev().take_while(|c| **c != b'\n').count() + 1;
    let span =
      Span { line: line as u32, column: column as u32, offset: offset as u32, length: 1, file: file as u32 };
    error(span, "C111", "The source is not valid UTF-8").in_file(path)
  })
}

impl Modules<'_> {
  /// Dependencies come first because their code runs first, and because the
  /// parser needs the names of imported structs.
  fn load(&mut self, path: &str, identity: String, text: Cow<'static, str>) -> u32 {
    let index = self.files.len();
    let file = index as u32;
    self.files.push(File { identity, module: None });
    self.tree.files.push(path.to_owned());
    self.tree.texts.push(Cow::Borrowed(""));
    let mut imports = scan_imports(&text, file);
    let mut structs = HashSet::new();
    for import in &mut imports {
      match self.load_import(path, &import.path) {
        Ok(module) => import.module = module,
        Err(problem) => self.report(*problem),
      }
      self.imported_structs(import, &mut structs);
    }
    let (mut script, problems) = parse(&text, file, structs, index == 0 && self.open_end);
    script.package = self.loader.package(path);
    if index == 0 {
      self.root_is_valid = problems.is_empty();
    }
    for problem in problems {
      self.report(problem);
    }
    for item in &mut script.items {
      if let ItemKind::Import(import) = &mut item.kind {
        let scanned = imports.iter().rev().find(|scanned| scanned.path.text == import.path.text);
        if let Some(scanned) = scanned {
          import.module = scanned.module;
        }
        self.import_macros(import);
      }
    }
    self.find_libraries(path, &mut script);
    for problem in write_derives(&self.tree, &mut script) {
      self.report(problem);
    }
    if let Some(kept) = self.tree.texts.get_mut(index) {
      *kept = text;
    }
    let module = self.tree.scripts.len() as u32;
    self.tree.scripts.push(script);
    if let Some(file) = self.files.get_mut(index) {
      file.module = Some(module);
    }
    module
  }

  /// The files of the libraries of C. Each one has at most one error.
  fn find_libraries(&mut self, path: &str, script: &mut Script) {
    let mut found: HashMap<Text, Option<Text>> = HashMap::new();
    for item in &mut script.items {
      let ItemKind::Function(function) = &mut item.kind else { continue };
      let Some(foreign) = Rc::get_mut(function).and_then(|function| function.foreign.as_mut()) else {
        continue;
      };
      let name = foreign.library.clone();
      let file =
        found.entry(name.text.clone()).or_insert_with(|| match self.loader.library(path, &name.text) {
          Ok(file) => Some(file.into()),
          Err(problem) => {
            let problem =
              if problem.path.is_empty() { error(name.span, problem.code, problem.message) } else { problem };
            self.problems.push(*problem.in_file(path));
            None
          }
        });
      if let Some(file) = file {
        foreign.file = file.clone();
      }
    }
  }

  fn report(&mut self, mut problem: Diagnostic) {
    if problem.path.is_empty()
      && let Some(path) = self.tree.files.get(problem.span.file as usize)
    {
      problem.path.clone_from(path);
    }
    self.problems.push(problem);
  }

  /// The text of a file, which nobody reads again if it is wrong.
  fn content(&mut self, source: Source) -> Result<(String, String, String)> {
    let Source { path, identity, text, .. } = source;
    match decode(text, &path, self.files.len()) {
      Ok(content) => Ok((path, identity, content)),
      Err(problem) => {
        self.files.push(File { identity, module: Some(UNREADABLE) });
        self.tree.files.push(path);
        self.tree.texts.push(Cow::Borrowed(""));
        Err(problem)
      }
    }
  }

  /// Who imports a macro needs its functions too.
  fn import_macros(&self, import: &mut Import) {
    let Module::File(module) = import.module else { return };
    let mut found = Vec::new();
    for ImportedName { name, local } in &import.names {
      if let Export::Found(Found { item, .. }) = find_export(&self.tree, module, &name.text)
        && let ItemKind::Macro { parts, .. } = &item.kind
      {
        let renamed =
          |from: &Name, text: &str, part: &Text| Name { text: part_name(text, part), ..from.clone() };
        found.extend(parts.iter().map(|part| ImportedName {
          name: renamed(name, &name.text, part),
          local: renamed(local, &local.text, part),
        }));
      }
    }
    import.names.extend(found);
  }

  /// The names that start a literal, as in `User {` or `users.User {`.
  fn imported_structs(&self, import: &Import, structs: &mut HashSet<Text>) {
    if let (Some(space), Module::File(module)) = (&import.space, import.module) {
      for name in self.tree.scripts.get(module as usize).into_iter().flat_map(exported_types) {
        if starts_literal(&self.tree, module, &name) {
          structs.insert(format!("{}.{name}", space.text).into());
        }
      }
    }
    for imported in &import.names {
      let literal = match import.module {
        Module::File(module) => starts_literal(&self.tree, module, &imported.name.text),
        Module::Builtin => is_capitalized(&imported.name.text),
      };
      if literal {
        structs.insert(imported.local.text.clone());
      }
    }
  }

  /// The module of a file that is already loaded. Stops at a cycle.
  fn loaded(&self, identity: &str, path: &Name) -> Result<Option<u32>> {
    let Some(file) = self.files.iter().find(|file| file.identity == identity) else {
      return Ok(None);
    };
    match file.module {
      Some(module) => Ok(Some(module)),
      None => {
        let message = format!("Import cycle: '{}' already imports this file", clip(&path.text, 150));
        Err(error(path.span, "C309", message))
      }
    }
  }

  /// The path of a std module has brackets so that it never names a file of the
  /// user.
  fn load_std(&mut self, path: &Name) -> Result<u32> {
    let Some(source) = (self.std)(&path.text) else {
      let message = format!("Unknown module '{}'", clip(&path.text, 150));
      return Err(error(path.span, "C310", message));
    };
    let name = format!("<{}>", path.text);
    if let Some(module) = self.loaded(&name, path)? {
      return Ok(module);
    }
    let module = self.load(&name, name.clone(), Cow::Borrowed(source));
    if let Some(script) = self.tree.scripts.get_mut(module as usize) {
      script.library = Some(path.text.clone());
    }
    Ok(module)
  }

  /// Nothing if the file does not exist or cannot be read, which the caller
  /// explains.
  fn open(&mut self, importer: &str, target: &str, path: &Name) -> Result<std::result::Result<Source, bool>> {
    match self.loader.open(importer, target) {
      Ok(source) => Ok(Ok(source)),
      Err(OpenError::Missing) => Ok(Err(false)),
      Err(OpenError::Unreadable) => Ok(Err(true)),
      Err(OpenError::Explained(problem)) if problem.path.is_empty() => {
        Err(error(path.span, problem.code, problem.message))
      }
      Err(OpenError::Explained(problem)) => Err(problem),
    }
  }

  fn load_import(&mut self, importer: &str, path: &Name) -> Result<Module> {
    let text = &*path.text;
    if text.is_empty() || path.span.length > 1024 || text.contains(['\\', '{', '}']) {
      return Err(error(path.span, "C103", "Invalid module path"));
    }
    if text == "std/console" || text == "std/io" {
      return Ok(Module::Builtin);
    }
    let relative = text.starts_with("./") || text.starts_with("../");
    if let Some(name) = given_name(importer, text) {
      return self.load_std(&Name { text: name.into(), ..path.clone() }).map(Module::File);
    }
    let package = !relative && (!text.starts_with('@') || !text.contains('/'));
    // Without an extension the path is a folder.
    let folder = !package && !text.ends_with(".peak");
    let mut target = text.to_owned();
    if folder {
      target.push_str(if text.ends_with('/') { "index.peak" } else { "/index.peak" });
    }
    let cannot =
      |verb: &str, target: &str| error(path.span, "C307", format!("Cannot {verb} '{}'", clip(target, 150)));
    let source = match self.open(importer, &target, path)? {
      Ok(source) => source,
      Err(true) => return Err(cannot("read", &target)),
      Err(false) => return Err(self.missing(importer, path, package, folder, &target)?),
    };
    if let Some(module) = self.loaded(&source.identity, path)? {
      return Ok(Module::File(module));
    }
    let (path, identity, content) = self.content(source)?;
    Ok(Module::File(self.load(&path, identity, content.into())))
  }

  /// Explains why the import of a file that does not exist is wrong.
  fn missing(
    &mut self,
    importer: &str,
    path: &Name,
    package: bool,
    folder: bool,
    target: &str,
  ) -> Result<Box<Diagnostic>> {
    let text = &*path.text;
    if package {
      let message = format!("Unknown module '{}'. The path of a file starts with ./ or ../", clip(text, 150));
      return Ok(error(path.span, "C310", message));
    }
    let mut target = target.to_owned();
    if folder && !text.ends_with('/') {
      let file = format!("{text}.peak");
      if !matches!(self.open(importer, &file, path)?, Err(false)) {
        let message = format!("Write the extension of the file: \"{}.peak\"", clip(text, 150));
        return Ok(error(path.span, "C307", message));
      }
      target = format!("{text}/index.peak");
    }
    Ok(error(path.span, "C307", format!("Cannot open '{}'", clip(&target, 150))))
  }

  fn load_program(&mut self, root: Source) -> Result<()> {
    let tests = root.tests;
    self.open_end = root.open_end;
    let (path, identity, content) = self.content(root)?;
    let main = self.load(&path, identity, content.into());
    let prelude = Name { text: Text::from("std/prelude"), span: Span::default(), after: Span::default() };
    self.tree.prelude = self.load_std(&prelude)? as usize;
    // Only the root file can keep its tests.
    for (module, script) in self.tree.scripts.iter_mut().enumerate() {
      if module != main as usize || !tests {
        drop_tests(script);
      }
    }
    Ok(())
  }
}

/// The module of the language that an import names. Only another file of its
/// module can name one that ends in `.peak`.
fn given_name(importer: &str, text: &str) -> Option<String> {
  let module = importer.strip_prefix('<').and_then(|name| name.strip_suffix('>'));
  if let (Some(module), Some(file)) = (module, text.strip_prefix("./")) {
    let folder = module.strip_suffix(".peak").and_then(|name| name.rsplit_once('/'));
    return Some(format!("{}/{file}", folder.map_or(module, |(folder, _)| folder)));
  }
  let given = text.starts_with("std/") || text.starts_with("peak/");
  // Without the extension it is not a module, and the error says so.
  given.then(|| text.strip_suffix(".peak").unwrap_or(text).to_owned())
}

fn is_capitalized(name: &str) -> bool {
  name.starts_with(|first: char| first.is_ascii_uppercase())
}

/// The names of the types that a file exports, and the ones that it passes on.
fn exported_types(script: &Script) -> Vec<Text> {
  let exported = script.items.iter().filter(|item| item.exported);
  let names = exported.flat_map(|item| match &item.kind {
    ItemKind::Type(definition) => vec![definition.name.text.clone()],
    ItemKind::Alias { name, .. } => vec![name.text.clone()],
    ItemKind::Import(import) => import.names.iter().map(|name| name.local.text.clone()).collect(),
    _ => Vec::new(),
  });
  names.collect()
}

fn starts_literal(tree: &Tree, module: u32, name: &str) -> bool {
  match find_export(tree, module, name) {
    Export::Found(found) => match &found.item.kind {
      ItemKind::Type(definition) => definition.is_struct,
      ItemKind::Alias { .. } => true,
      _ => false,
    },
    // The import has an error. Its literals should not add more.
    Export::Missing { .. } => is_capitalized(name),
  }
}

fn drop_tests(script: &mut Script) {
  script.items.retain(|item| {
    !matches!(&item.kind, ItemKind::Statement(statement) if matches!(statement.kind, StatementKind::Test(_)))
  });
}

/// Parses a program and everything that it imports. `std` gives the source of a
/// module such as "std/math".
pub fn load_modules(root: Source, loader: &mut dyn Loader, std: fn(&str) -> Option<&'static str>) -> Loaded {
  let mut modules = Modules {
    files: Vec::new(),
    tree: Tree::default(),
    loader,
    problems: Vec::new(),
    std,
    root_is_valid: false,
    open_end: false,
  };
  if let Err(problem) = modules.load_program(root) {
    modules.report(*problem);
  }
  let Modules { tree, mut problems, root_is_valid, .. } = modules;
  problems.sort_by_key(|problem| (problem.span.file, problem.span.offset));
  Loaded { tree, problems, root_is_valid }
}
