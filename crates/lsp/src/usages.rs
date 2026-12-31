//! Finds a name in the whole project and changes it.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use peak_check::{Meaning, Note};
use peak_source::Span;

use crate::documents::{Document, Documents};
use crate::index::{Index, Site};
use crate::position::Encoding;
use crate::problems::check;

/// A project with more files than these is not searched further.
const MOST_FILES: usize = 10_000;

/// What to look for: a declaration, and the name that some files give to it.
pub(crate) struct Wanted {
  /// Of the declaration.
  pub site: Site,
  pub name: Arc<str>,
  /// The file where an import gives this name, if it is not the declared one.
  alias_in: Option<String>,
}

/// Offsets and lengths in each file, by its path.
pub(crate) type Places = BTreeMap<String, Vec<Span>>;

impl Wanted {
  /// None for a name that the language gives.
  pub(crate) fn new(index: &Index, note: &Note, document: &Document, documents: &Documents) -> Option<Self> {
    if note.meaning == Meaning::Module || &*note.name == "this" {
      return None;
    }
    let target = index.root_target(note.target?);
    let site = index.site(target)?;
    let source = crate::index::text_of(&site.file, documents)?;
    let start = site.offset as usize;
    let declared = source.get(start..start + target.length as usize)?;
    let alias_in = (*note.name != *declared).then(|| document.identity.clone());
    Some(Self { site, name: Arc::from(&*note.name), alias_in })
  }

  /// The places of the first file of a program.
  fn places(&self, index: &Index) -> Vec<Span> {
    let same = |note: &&Note| {
      *note.name == *self.name
        && note.meaning != Meaning::Module
        && note.target.and_then(|target| index.site(index.root_target(target))).as_ref() == Some(&self.site)
    };
    let mut places: Vec<Span> = index.notes().filter(same).map(|note| note.span).collect();
    places.dedup_by_key(|span| span.offset);
    places
  }

  /// Every file of the project that has the name, with its uses.
  pub(crate) fn find(&self, document: &Document, documents: &Documents) -> Places {
    let mut places = Places::new();
    let files = match &self.alias_in {
      Some(_) => vec![document.clone()],
      None => candidates(document, documents, &self.name),
    };
    for file in files {
      if let Some(index) = Index::new(&file, documents) {
        let found = self.places(&index);
        if !found.is_empty() {
          places.insert(file.identity, found);
        }
      }
    }
    places
  }
}

/// The open files and the ones of the project whose text has the name.
fn candidates(document: &Document, documents: &Documents, name: &str) -> Vec<Document> {
  let mut found: Vec<Document> = documents.iter().filter(|open| open.text.contains(name)).cloned().collect();
  let mut left = MOST_FILES;
  let (folder, deep) = project_folder(Path::new(&document.identity));
  visit(&folder, deep, &mut left, &mut |path| {
    let path = peak_project::identity(&path.to_string_lossy());
    if found.iter().any(|known| known.identity == path) {
      return;
    }
    if let Some(file) = Document::from_disk(path).filter(|file| file.text.contains(name)) {
      found.push(file);
    }
  });
  found
}

/// The folder to search, and whether to enter in the ones inside. A file that is
/// in no project only has its neighbours.
pub(crate) fn project_folder(file: &Path) -> (PathBuf, bool) {
  let folder = file.parent().unwrap_or(Path::new("/"));
  let holds = |name: &'static str| move |folder: &&Path| folder.join(name).exists();
  let found =
    folder.ancestors().find(holds(".git")).or_else(|| folder.ancestors().filter(holds("peak.toml")).last());
  found.map_or_else(|| (folder.to_owned(), false), |found| (found.to_owned(), true))
}

/// Without links, hidden folders and the packages of others.
fn visit(folder: &Path, deep: bool, left: &mut usize, file: &mut impl FnMut(&Path)) {
  let Ok(entries) = fs::read_dir(folder) else { return };
  let mut entries: Vec<_> = entries.flatten().collect();
  entries.sort_by_key(fs::DirEntry::file_name);
  for entry in entries {
    let (Ok(kind), name) = (entry.file_type(), entry.file_name()) else { continue };
    let name = name.to_string_lossy();
    if *left == 0 || name.starts_with('.') {
      continue;
    }
    *left -= 1;
    if kind.is_dir() {
      if deep && !matches!(&*name, "vendor" | "node_modules" | "target") {
        visit(&entry.path(), deep, left, file);
      }
    } else if kind.is_file() && name.ends_with(".peak") {
      file(&entry.path());
    }
  }
}

/// The places to change for a new name, or why it cannot change. The programs
/// are checked with the new name before the editor changes anything.
pub(crate) fn rename(
  wanted: &Wanted,
  new: &str,
  document: &Document,
  documents: &Documents,
) -> Result<Places, String> {
  if !crate::words::is_free_name(new) {
    return Err(format!("'{new}' is not a valid name"));
  }
  if !Path::new(&wanted.site.file).is_absolute() || !in_project(&wanted.site.file, &document.identity) {
    return Err(format!("'{}' is declared outside this project", wanted.name));
  }
  let places = wanted.find(document, documents);
  if wanted.alias_in.is_none() && !places.contains_key(&wanted.site.file) {
    return Err(format!("Cannot find where '{}' is declared", wanted.name));
  }
  let mut after = documents.clone();
  for (file, spans) in &places {
    let before = find(file, documents).ok_or_else(|| format!("Cannot read {file}"))?;
    if has_errors(&before, documents) {
      return Err(format!("Fix the errors of {file} first"));
    }
    after.replace(before.with_text(&replaced(&before.text, spans, new)));
  }
  let moved = Wanted {
    site: Site {
      offset: shifted(wanted.site.offset, places.get(&wanted.site.file), new),
      file: wanted.site.file.clone(),
    },
    name: Arc::from(new),
    alias_in: wanted.alias_in.clone(),
  };
  for (file, spans) in &places {
    let changed = find(file, &after).ok_or_else(|| format!("Cannot read {file}"))?;
    let expected: Vec<u32> = spans.iter().map(|span| shifted(span.offset, Some(spans), new)).collect();
    let found = Index::new(&changed, &after).map(|index| moved.places(&index)).unwrap_or_default();
    let same = found.iter().map(|span| span.offset).eq(expected);
    if !same || has_errors(&changed, &after) {
      return Err(format!("The name '{new}' would change what {file} means"));
    }
  }
  Ok(places)
}

fn in_project(file: &str, document: &str) -> bool {
  let (folder, _) = project_folder(Path::new(document));
  let inside = Path::new(file).strip_prefix(folder);
  let hidden = |part: &str| part == "vendor" || part.starts_with('.');
  inside.is_ok_and(|path| !path.iter().any(|part| hidden(&part.to_string_lossy())))
}

fn find(file: &str, documents: &Documents) -> Option<Document> {
  let open = documents.iter().find(|open| open.identity == file).cloned();
  open.or_else(|| Document::from_disk(file.to_owned()))
}

fn has_errors(root: &Document, documents: &Documents) -> bool {
  check(root, documents, Encoding::Utf8).values().any(|found| !found.is_empty())
}

fn replaced(text: &str, spans: &[Span], new: &str) -> String {
  let (mut result, mut from) = (String::with_capacity(text.len()), 0);
  for span in spans {
    result.push_str(text.get(from..span.offset as usize).unwrap_or_default());
    result.push_str(new);
    from = (span.offset + span.length) as usize;
  }
  result.push_str(text.get(from..).unwrap_or_default());
  result
}

/// Where a byte is after the change of the places before it.
fn shifted(offset: u32, spans: Option<&Vec<Span>>, new: &str) -> u32 {
  let before = spans.into_iter().flatten().filter(|span| span.offset < offset);
  before.fold(offset, |offset, span| offset + new.len() as u32 - span.length)
}
