//! The `.peak` files inside a folder.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::Path;

/// In the order of their names, so that the output is always the same.
#[derive(Default)]
pub(crate) struct Found {
  pub files: Vec<OsString>,
  /// Folders that could not be read.
  pub unreadable: Vec<OsString>,
}

pub(crate) fn sources(folder: &OsStr) -> Found {
  let mut found = Found::default();
  add(&mut found, folder);
  found
}

fn add(found: &mut Found, folder: &OsStr) {
  let Some(names) = names(Path::new(folder)) else {
    return found.unreadable.push(folder.to_owned());
  };
  let bytes = folder.as_encoded_bytes();
  for name in names {
    let mut child = OsString::new();
    if bytes != b"." {
      child.push(folder);
      if !bytes.ends_with(b"/") {
        child.push("/");
      }
    }
    child.push(name);
    // Without following links, which could go back to the same folder.
    let Ok(info) = fs::symlink_metadata(&child) else { continue };
    if info.is_dir() {
      add(found, &child);
    } else if info.is_file() && child.as_encoded_bytes().ends_with(b".peak") {
      found.files.push(child);
    }
  }
}

/// The entries of a folder in the order of their bytes, without the hidden ones
/// and the copies of packages.
fn names(folder: &Path) -> Option<Vec<OsString>> {
  let mut names = Vec::new();
  for entry in fs::read_dir(folder).ok()? {
    let name = entry.ok()?.file_name();
    if !name.as_encoded_bytes().starts_with(b".") && name != "vendor" {
      names.push(name);
    }
  }
  names.sort_by(|a, b| a.as_encoded_bytes().cmp(b.as_encoded_bytes()));
  Some(names)
}
