//! What the names of an open file mean, and where they are declared.

use std::borrow::Cow;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};

use peak_check::{Meaning, Names, Note, Offers, explore};
use peak_source::Span;
use peak_syntax::ast::{ItemKind, Script, Tree};

use crate::docs::Docs;
use crate::documents::{Document, Documents};

/// A place that is the same in every program that uses the file.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Site {
  /// The identity of a file, or the name of a standard module.
  pub file: String,
  pub offset: u32,
}

pub(crate) struct Index {
  pub tree: Tree,
  pub docs: Docs,
  names: Names,
  /// The text of the first file.
  pub text: String,
}

impl Index {
  /// Reads a program that can have errors. None if the compiler has a bug.
  pub(crate) fn new(root: &Document, documents: &Documents) -> Option<Self> {
    let mut files = documents.files(root);
    let read = || {
      let tree = peak_syntax::load_modules(root.source(), &mut files, peak_std::source).tree;
      let names = explore(&tree, peak_std::find_native);
      (tree, names)
    };
    let (tree, names) = catch_unwind(AssertUnwindSafe(read)).ok()?;
    let docs = Docs::new(&tree);
    Some(Self { tree, docs, names, text: root.text.to_string() })
  }

  /// The names of the first file. Code that the compiler writes has names that
  /// are not in the text.
  pub(crate) fn notes(&self) -> impl Iterator<Item = &Note> {
    self.names.notes.iter().take_while(|note| note.span.file == 0).filter(|note| {
      let start = note.span.offset as usize;
      let written = self.text.get(start..start + note.span.length as usize);
      note.meaning == Meaning::Module || written == Some(&note.name)
    })
  }

  /// The note of the name at a byte of the first file, or just before it.
  pub(crate) fn note_at(&self, offset: usize) -> Option<&Note> {
    let touches = |note: &&Note| {
      let start = note.span.offset as usize;
      (start..=start + note.span.length as usize).contains(&offset)
    };
    self.notes().filter(touches).last()
  }

  /// What can go at the cursor, if the text has the name for it.
  pub(crate) fn offers(&self) -> &Offers {
    &self.names.offers
  }

  /// The file of a span, as in `Site`.
  pub(crate) fn file(&self, span: Span) -> Option<String> {
    let path = self.tree.files.get(span.file as usize)?;
    // The compiler writes `<std/math>`.
    let module = path.strip_prefix('<').and_then(|name| name.strip_suffix('>'));
    let module = module.filter(|name| peak_std::source(name).is_some());
    Some(module.map_or_else(|| peak_project::identity(path), str::to_owned))
  }

  pub(crate) fn site(&self, span: Span) -> Option<Site> {
    Some(Site { file: self.file(span)?, offset: span.offset })
  }

  /// The declaration that decides the name: the one of the interface for a
  /// method that implements it.
  pub(crate) fn root_target(&self, target: Span) -> Span {
    let contract = self.names.contracts.iter().find(|(method, _)| *method == target);
    contract.map_or(target, |(_, declared)| *declared)
  }

  /// The names that the first file can write after `#`.
  pub(crate) fn macros(&self) -> Vec<&str> {
    let items = self.script().into_iter().flat_map(|script| &script.items);
    let names = items.flat_map(|item| match &item.kind {
      ItemKind::Macro { name, .. } | ItemKind::Decorator { name, .. } => vec![&*name.text],
      ItemKind::Import(import) => import.names.iter().filter_map(|name| macro_of(&name.local.text)).collect(),
      _ => Vec::new(),
    });
    let mut names: Vec<&str> = names.collect();
    names.dedup();
    names
  }

  /// The items of the first file.
  pub(crate) fn script(&self) -> Option<&Script> {
    let own = |script: &&Script| script.items.first().is_some_and(|item| item.start.file == 0);
    self.tree.scripts.iter().find(own)
  }
}

/// The import of a macro also has its functions, such as `#json.list`.
fn macro_of(local: &str) -> Option<&str> {
  local.strip_prefix('#')?.rsplit_once('.').map(|(name, _)| name)
}

/// The text of a file, as in `Site`. The editor goes before the disk.
pub(crate) fn text_of<'d>(file: &str, documents: &'d Documents) -> Option<Cow<'d, str>> {
  if let Some(open) = documents.iter().find(|document| document.identity == file) {
    return Some(Cow::Borrowed(&open.text));
  }
  if let Some(source) = peak_std::source(file) {
    return Some(Cow::Borrowed(source));
  }
  fs::read_to_string(file).ok().map(Cow::Owned)
}
