//! The comments of the declarations, as an editor shows them.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use peak_check::{Meaning, Note};
use peak_source::Span;
use peak_syntax::ast::{FunctionNode, ItemKind, Script, Tree};
use peak_syntax::docs::{Doc, TagKind, documented};

use crate::index::Index;

/// The comments of a file, by the offset of the names.
type ByName = HashMap<u32, Doc>;

/// Reads the comments of each file when someone needs them.
pub(crate) struct Docs {
  files: Vec<OnceCell<ByName>>,
}

impl Docs {
  pub(crate) fn new(tree: &Tree) -> Self {
    Self { files: tree.texts.iter().map(|_| OnceCell::new()).collect() }
  }

  fn find(&self, tree: &Tree, target: Span) -> Option<&Doc> {
    let at = target.file as usize;
    let text = tree.texts.get(at)?;
    let read = || documented(text).iter().map(|found| (found.name.offset, found.doc())).collect();
    self.files.get(at)?.get_or_init(read).get(&target.offset)
  }
}

/// The comments of what has no source in a program, by owner and name.
fn given(note: &Note) -> Option<&'static Doc> {
  static GIVEN: OnceLock<HashMap<String, Doc>> = OnceLock::new();
  let read = || {
    let text = peak_std::GIVEN;
    let named = documented(text).into_iter().filter_map(|found| {
      let start = found.name.offset as usize;
      let name = text.get(start..start + found.name.length as usize)?;
      Some((format!("{}.{name}", found.owner), found.doc()))
    });
    named.collect()
  };
  GIVEN.get_or_init(read).get(&format!("{}.{}", note.owner, note.name))
}

fn functions(script: &Script) -> impl Iterator<Item = &FunctionNode> {
  script
    .items
    .iter()
    .flat_map(|item| match &item.kind {
      ItemKind::Function(function) => std::slice::from_ref(function),
      ItemKind::Interface { methods, .. } => methods,
      _ => &[],
    })
    .map(|function| &**function)
}

impl Index {
  /// The comment of what a note names. A method without one has the comment of
  /// its interface.
  pub(crate) fn doc(&self, note: &Note) -> Option<&Doc> {
    let Some(target) = note.target else { return given(note) };
    self.docs.find(&self.tree, target).or_else(|| self.docs.find(&self.tree, self.root_target(target)))
  }

  pub(crate) fn is_deprecated(&self, note: &Note) -> bool {
    self.doc(note).is_some_and(|doc| doc.find(TagKind::Deprecated).is_some())
  }

  /// What the comment of a function says about its parameter.
  fn parameter(&self, target: Span) -> Option<&str> {
    let own = |script: &&Script| script.items.first().is_some_and(|item| item.start.file == target.file);
    let script = self.tree.scripts.iter().find(own)?;
    let (function, name) = functions(script).find_map(|function| {
      let mut names = function.parameters.iter().map(|parameter| &parameter.name);
      names.find(|name| name.span == target).map(|name| (function, name))
    })?;
    self.docs.find(&self.tree, function.name.span)?.parameter(&name.text)
  }

  /// All that is known about a note, in Markdown. Empty if it is nothing.
  pub(crate) fn explain(&self, note: &Note) -> String {
    let parameter =
      || note.target.filter(|_| note.meaning == Meaning::Parameter).and_then(|at| self.parameter(at));
    self.doc(note).map_or_else(|| parameter().unwrap_or_default().to_owned(), |doc| markdown(doc, true))
  }
}

/// A comment as the editors of TypeScript show it. The parameters can have
/// another place.
pub(crate) fn markdown(doc: &Doc, parameters: bool) -> String {
  let mut parts = Vec::new();
  // This is what the user has to see first.
  let first = |kind| kind != TagKind::Deprecated;
  let mut tags: Vec<_> = doc.tags.iter().collect();
  tags.sort_by_key(|tag| first(tag.kind));
  for tag in tags {
    let label = match tag.kind {
      TagKind::Parameter if !parameters => continue,
      TagKind::Parameter => format!("*@param* `{}`", tag.name),
      TagKind::TypeParameter => format!("*@typeParam* `{}`", tag.name),
      TagKind::Returns => "*@returns*".to_owned(),
      TagKind::Deprecated => "**@deprecated**".to_owned(),
      TagKind::Example => "*@example*".to_owned(),
      TagKind::See => "*@see*".to_owned(),
      TagKind::Since => "*@since*".to_owned(),
      TagKind::Other => format!("*@{}*", tag.name),
    };
    parts.push(match &*tag.text {
      "" => label,
      code if tag.kind == TagKind::Example && !code.contains("```") => {
        format!("{label}\n```peak\n{code}\n```")
      }
      text if tag.kind == TagKind::Example => format!("{label}\n\n{text}"),
      text => format!("{label} — {text}"),
    });
  }
  let deprecated = doc.tags.iter().filter(|tag| tag.kind == TagKind::Deprecated).count();
  if !doc.text.is_empty() {
    parts.insert(deprecated, doc.text.clone());
  }
  parts.join("\n\n")
}
