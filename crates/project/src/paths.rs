//! Paths as bytes, joined and compared as the C does it.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

pub(crate) fn bytes(path: &Path) -> &[u8] {
  path.as_os_str().as_bytes()
}

pub(crate) fn from_bytes(bytes: Vec<u8>) -> PathBuf {
  PathBuf::from(OsString::from_vec(bytes))
}

/// The folder, a slash and the rest, also if the rest starts with a slash.
pub(crate) fn join(folder: &Path, rest: &[u8]) -> PathBuf {
  from_bytes([bytes(folder), b"/", rest].concat())
}

/// Equal as texts, not as lists of components.
pub(crate) fn same(a: &Path, b: &Path) -> bool {
  bytes(a) == bytes(b)
}

pub(crate) fn is_inside(path: &Path, folder: &Path) -> bool {
  bytes(path).strip_prefix(bytes(folder)).is_some_and(|rest| rest.first().is_none_or(|&c| c == b'/'))
}

pub(crate) fn real_path(path: &Path) -> Option<PathBuf> {
  fs::canonicalize(path).ok()
}

/// None for the root and for a single name.
pub(crate) fn parent(path: &Path) -> Option<PathBuf> {
  let text = bytes(path);
  let slash = text.iter().rposition(|&c| c == b'/')?;
  if slash + 1 == text.len() {
    return None;
  }
  text.get(..slash.max(1)).map(|above| from_bytes(above.to_vec()))
}

pub(crate) fn exists(folder: &Path, file: &str) -> bool {
  join(folder, file.as_bytes()).try_exists().unwrap_or(false)
}

/// Whether there is a folder, maybe through a link.
pub(crate) fn is_folder(path: &Path) -> bool {
  exists(path, "")
}

pub(crate) fn create_folders(path: &Path) -> bool {
  let create = || match fs::create_dir(path) {
    Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error.kind()),
    _ => Ok(()),
  };
  match create() {
    Ok(()) => true,
    Err(io::ErrorKind::NotFound) => {
      parent(path).is_some_and(|above| create_folders(&above)) && create().is_ok()
    }
    Err(_) => false,
  }
}

/// The path from the current folder, which is what the errors show.
pub(crate) fn shown(path: &Path) -> PathBuf {
  match env::current_dir().ok().and_then(|here| real_path(&here)) {
    Some(here) => from_bytes(relative(bytes(&here), bytes(path))),
    None => path.to_path_buf(),
  }
}

fn relative(here: &[u8], path: &[u8]) -> Vec<u8> {
  let ends = |text: &[u8], at: usize| text.get(at).is_none_or(|&c| c == b'/');
  let mut common = 0;
  for i in 0..=here.len() {
    if ends(here, i) && ends(path, i) {
      common = i;
    }
    if here.get(i).is_none() || here.get(i) != path.get(i) {
      break;
    }
  }
  if common == 0 {
    return path.to_vec();
  }
  let start = common + usize::from(path.get(common) == Some(&b'/'));
  // One step up for each folder that is only in the current one.
  let steps = here.get(common..).unwrap_or_default().iter().filter(|&&c| c == b'/').count();
  let mut result = b"../".repeat(steps);
  result.extend_from_slice(path.get(start..).unwrap_or_default());
  result
}

#[cfg(test)]
mod tests {
  use std::path::Path;

  use super::{is_inside, join, parent, relative};

  #[test]
  fn shown_from_the_current_folder() {
    assert_eq!(relative(b"/a/b", b"/a/b/c/d"), b"c/d");
    assert_eq!(relative(b"/a/b", b"/a/bc"), b"../bc");
    assert_eq!(relative(b"/a/b/c", b"/a/x"), b"../../x");
    assert_eq!(relative(b"/a/b", b"/z"), b"/z");
    assert_eq!(relative(b"/a/b", b"/a/b"), b"");
  }

  #[test]
  fn folders() {
    assert_eq!(parent(Path::new("/a")).as_deref(), Some(Path::new("/")));
    assert_eq!(parent(Path::new("/a/b")).as_deref(), Some(Path::new("/a")));
    assert_eq!(parent(Path::new("/")), None);
    assert_eq!(parent(Path::new("a")), None);
    assert_eq!(join(Path::new("/a"), b"/b").as_os_str(), "/a//b");
    assert!(is_inside(Path::new("/a/b"), Path::new("/a")));
    assert!(!is_inside(Path::new("/ab"), Path::new("/a")));
  }
}
