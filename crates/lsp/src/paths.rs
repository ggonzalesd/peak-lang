//! The paths that an import can have.

use std::fs;
use std::path::Path;

use crate::documents::Document;

/// The path of an import until the cursor, and where it starts. None if the
/// cursor is not in one.
pub(crate) fn written_path(text: &str, offset: usize) -> Option<(usize, &str)> {
  let before = text.get(..offset)?;
  let line = before.rfind('\n').map_or(0, |at| at + 1);
  let quote = line + before.get(line..)?.rfind('"')?;
  let word = before.get(line..quote)?.trim_end();
  let start = word.strip_suffix("from")?;
  let whole = !start.ends_with(|c: char| c == '_' || c.is_alphanumeric());
  whole.then_some((quote + 1, before.get(quote + 1..)?))
}

/// The modules of the language, or what is in the folder that is written.
/// True in the ones that are folders.
pub(crate) fn paths(document: &Document, written: &str) -> Vec<(String, bool)> {
  if !written.starts_with('.') {
    let given = peak_std::MODULES.iter().map(|name| ((*name).to_owned(), false));
    return given.chain([("./".to_owned(), true), ("../".to_owned(), true)]).collect();
  }
  let Some(slash) = written.rfind('/') else {
    return vec![("./".to_owned(), true), ("../".to_owned(), true)];
  };
  let start = written.get(..=slash).unwrap_or_default();
  let Some(folder) = Path::new(&document.path).parent().map(|folder| folder.join(start)) else {
    return Vec::new();
  };
  let mut found = Vec::new();
  for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
    let name = entry.file_name().to_string_lossy().into_owned();
    let is_folder = entry.path().is_dir();
    let own = document.path == entry.path().to_string_lossy()
      || document.path.ends_with(&format!("/{name}")) && start == "./";
    if name.starts_with('.') || own && !is_folder {
      continue;
    }
    if is_folder {
      found.push((format!("{start}{name}/"), true));
    } else if name.ends_with(".peak") && !name.ends_with(".test.peak") {
      found.push((format!("{start}{name}"), false));
    }
  }
  found.sort();
  found
}

#[cfg(test)]
mod tests {
  use super::written_path;

  #[test]
  fn paths_of_imports() {
    let find = |text: &'static str| written_path(text, text.len());
    assert_eq!(find("let a = 1;\nfrom \"std/ma"), Some((17, "std/ma")));
    assert_eq!(find("from \""), Some((6, "")));
    assert_eq!(find("from \"a\" import { "), None);
    assert_eq!(find("let from_x = \"a"), None);
    assert_eq!(find("xfrom \"a"), None);
  }
}
