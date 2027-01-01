//! What compiles and should change: uses of something deprecated, comments that
//! explain a parameter that does not exist, tasks whose error nobody sees,
//! lists without values and variables that nobody uses.

use std::collections::{HashMap, HashSet};

use peak_source::{Diagnostic, Span, clip};
use peak_syntax::ast::{FunctionNode, Item, ItemKind, Name, StatementKind, Tree, TypeParameter};
use peak_syntax::docs::{Doc, TagKind, documented};

use crate::notes::{Meaning, Names};
use crate::suggest::did_you_mean;

/// The warnings of a program, in the order of its files. The standard modules
/// have none. Code with errors can hide the uses of a variable, so those
/// warnings need a program that compiles.
pub fn warnings(tree: &Tree, names: &Names, compiles: bool) -> Vec<Diagnostic> {
  let mut found = Vec::new();
  uses(tree, names, &mut found);
  parameters(tree, &mut found);
  if compiles {
    variables(tree, names, &mut found);
  }
  outputs(tree, names, &mut found);
  found.sort_by_key(|warning| (warning.span.file, warning.span.offset));
  found.dedup_by_key(|warning| (warning.span.file, warning.span.offset));
  found
}

pub(crate) fn is_library(tree: &Tree, file: u32) -> bool {
  tree.files.get(file as usize).is_none_or(|path| path.starts_with('<'))
}

fn warning(tree: &Tree, span: Span, code: &'static str, message: &str) -> Diagnostic {
  let path = tree.files.get(span.file as usize).cloned().unwrap_or_default();
  *Diagnostic::new(span, code, clip(message, 255)).in_file(path)
}

/// Whether the source has this name there. The compiler also makes names.
fn is_written(tree: &Tree, span: Span, name: &str) -> bool {
  let start = span.offset as usize;
  let text = tree.texts.get(span.file as usize);
  text.and_then(|text| text.get(start..start + span.length as usize)) == Some(name)
}

fn uses(tree: &Tree, names: &Names, found: &mut Vec<Diagnostic>) {
  let mut deprecated = HashMap::new();
  for (file, text) in tree.texts.iter().enumerate().filter(|(_, text)| text.contains("@deprecated")) {
    for declared in documented(text) {
      if let Some(tag) = declared.doc().find(TagKind::Deprecated) {
        deprecated.insert((file as u32, declared.name.offset), tag.text.clone());
      }
    }
  }
  if deprecated.is_empty() {
    return;
  }
  for note in &names.notes {
    let Some(target) = note.target.filter(|target| *target != note.span) else { continue };
    let Some(reason) = deprecated.get(&(target.file, target.offset)) else { continue };
    if is_library(tree, note.span.file)
      || note.meaning == Meaning::Module
      || !is_written(tree, note.span, &note.name)
    {
      continue;
    }
    let reason = reason.lines().next().unwrap_or_default();
    let space = if reason.is_empty() { "" } else { ". " };
    let message = format!("'{}' is deprecated{space}{}", note.name, reason.trim_end_matches('.'));
    found.push(warning(tree, note.span, "W001", &message));
  }
}

/// Loops that lose the last value of a generator, and lists without values.
fn outputs(tree: &Tree, names: &Names, found: &mut Vec<Diagnostic>) {
  for span in names.outputs.iter().filter(|span| !is_library(tree, span.file)) {
    let message =
      "Nobody can read the output of this generator. Keep it in a variable first, and call '.output()' after";
    found.push(warning(tree, *span, "W004", message));
  }
  for span in names.empty_lists.iter().filter(|span| !is_library(tree, span.file)) {
    let message =
      "This list has no values, because the function gives none. Use 'for' to do something with each one";
    found.push(warning(tree, *span, "W006", message));
  }
}

/// Variables that nobody uses. If one has a task that can fail, that matters more.
fn variables(tree: &Tree, names: &Names, found: &mut Vec<Diagnostic>) {
  if names.tasks.is_empty() && names.declared.is_empty() {
    return;
  }
  let place = |span: Span| (span.file, span.offset);
  let used = names.notes.iter().filter(|note| note.target != Some(note.span));
  let used: HashSet<_> = used.filter_map(|note| note.target.map(place)).collect();
  // Another file can use them.
  let exported = tree.scripts.iter().flat_map(|script| &script.items).filter(|item| item.exported);
  let exported: HashSet<_> = exported.flat_map(declared).map(|name| place(name.span)).collect();
  let unused = |name: &&Name| {
    let at = place(name.span);
    !is_library(tree, name.span.file)
      && is_written(tree, name.span, &name.text)
      && !used.contains(&at)
      && !exported.contains(&at)
  };
  for name in names.tasks.iter().filter(unused) {
    let message = format!(
      "Nobody awaits '{}', so its error would only appear at the end. Await it, or ignore it with 'const _ ='",
      name.text
    );
    found.push(warning(tree, name.span, "W003", &message));
  }
  for name in names.declared.iter().filter(unused).filter(|name| !name.text.starts_with('_')) {
    let message = format!("Nobody uses '{0}'. If that is on purpose, name it '_{0}'", name.text);
    found.push(warning(tree, name.span, "W005", &message));
  }
}

fn declared(item: &Item) -> Vec<&Name> {
  let ItemKind::Statement(statement) = &item.kind else { return Vec::new() };
  match &statement.kind {
    StatementKind::Let(declared) => declared.binding.names(),
    _ => Vec::new(),
  }
}

fn parameters(tree: &Tree, found: &mut Vec<Diagnostic>) {
  for script in &tree.scripts {
    let Some(file) = script.items.first().map(|item| item.start.file) else { continue };
    let Some(text) = tree.texts.get(file as usize).filter(|_| !is_library(tree, file)) else { continue };
    let docs: HashMap<_, _> = documented(text).iter().map(|found| (found.name.offset, found.doc())).collect();
    if docs.is_empty() {
      continue;
    }
    for item in &script.items {
      match &item.kind {
        ItemKind::Function(function) => check_function(tree, function, &docs, found),
        ItemKind::Interface { methods, .. } => {
          methods.iter().for_each(|method| check_function(tree, method, &docs, found));
        }
        _ => {}
      }
    }
  }
}

fn check_function(
  tree: &Tree,
  function: &FunctionNode,
  docs: &HashMap<u32, Doc>,
  found: &mut Vec<Diagnostic>,
) {
  let name = &function.name;
  let Some(doc) = docs.get(&name.span.offset) else { return };
  for tag in doc.tags.iter().filter(|tag| !tag.name.is_empty()) {
    let (what, known): (_, Vec<&str>) = match tag.kind {
      TagKind::Parameter => {
        ("parameter", function.parameters.iter().map(|parameter| &*parameter.name.text).collect())
      }
      TagKind::TypeParameter => ("type parameter", type_names(&function.generics)),
      _ => continue,
    };
    if !known.contains(&&*tag.name) {
      let hint = did_you_mean(&tag.name, known);
      let message = format!("'{}' has no {what} '{}'{hint}", name.text, tag.name);
      let span = Span { file: name.span.file, ..tag.span };
      found.push(warning(tree, span, "W002", &message));
    }
  }
}

fn type_names(generics: &[TypeParameter]) -> Vec<&str> {
  generics.iter().map(|parameter| &*parameter.name.text).collect()
}
