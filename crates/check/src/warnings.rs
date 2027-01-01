//! What compiles and should change: uses of something deprecated, comments that
//! explain a parameter that does not exist and tasks whose error nobody sees.

use std::collections::{HashMap, HashSet};

use peak_source::{Diagnostic, Span, clip};
use peak_syntax::ast::{Binding, FunctionNode, Item, ItemKind, Name, StatementKind, Tree, TypeParameter};
use peak_syntax::docs::{Doc, TagKind, documented};

use crate::notes::{Meaning, Names};
use crate::suggest::did_you_mean;

/// The warnings of a program, in the order of its files. The standard modules
/// have none.
pub fn warnings(tree: &Tree, names: &Names) -> Vec<Diagnostic> {
  let mut found = Vec::new();
  uses(tree, names, &mut found);
  parameters(tree, &mut found);
  tasks(tree, names, &mut found);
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
    let start = note.span.offset as usize;
    let text = tree.texts.get(note.span.file as usize);
    let written = text.and_then(|text| text.get(start..start + note.span.length as usize));
    // The compiler also writes code.
    if is_library(tree, note.span.file) || note.meaning == Meaning::Module || written != Some(&*note.name) {
      continue;
    }
    let reason = reason.lines().next().unwrap_or_default();
    let space = if reason.is_empty() { "" } else { ". " };
    let message = format!("'{}' is deprecated{space}{}", note.name, reason.trim_end_matches('.'));
    found.push(warning(tree, note.span, "W001", &message));
  }
}

/// Loops that lose the last value of a generator.
fn outputs(tree: &Tree, names: &Names, found: &mut Vec<Diagnostic>) {
  for span in names.outputs.iter().filter(|span| !is_library(tree, span.file)) {
    let message =
      "Nobody can read the output of this generator. Keep it in a variable first, and call '.output()' after";
    found.push(warning(tree, *span, "W004", message));
  }
}

/// Tasks that can fail in a variable that nobody uses.
fn tasks(tree: &Tree, names: &Names, found: &mut Vec<Diagnostic>) {
  if names.tasks.is_empty() {
    return;
  }
  let place = |span: Span| (span.file, span.offset);
  let used = names.notes.iter().filter(|note| note.target != Some(note.span));
  let used: HashSet<_> = used.filter_map(|note| note.target.map(place)).collect();
  // Another file can use them.
  let exported = tree.scripts.iter().flat_map(|script| &script.items).filter(|item| item.exported);
  let exported: HashSet<_> = exported.flat_map(variables).map(|name| place(name.span)).collect();
  for name in &names.tasks {
    let at = place(name.span);
    if !is_library(tree, name.span.file) && !used.contains(&at) && !exported.contains(&at) {
      let message = format!(
        "Nobody awaits '{}', so its error would only appear at the end. Await it, or ignore it with 'const _ ='",
        name.text
      );
      found.push(warning(tree, name.span, "W003", &message));
    }
  }
}

/// The names that a let declares.
fn variables(item: &Item) -> &[Name] {
  let ItemKind::Statement(statement) = &item.kind else { return &[] };
  match &statement.kind {
    StatementKind::Let(declared) => match &declared.binding {
      Binding::One(name) => std::slice::from_ref(name),
      Binding::Tuple(names) => names,
    },
    _ => &[],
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
