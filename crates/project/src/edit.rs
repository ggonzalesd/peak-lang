//! Changes the text of a peak.toml and replaces files in one step.

use std::fs::{self, File, OpenOptions, Permissions};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::manifest::{Entry, Manifest};
use crate::paths;

/// A new file next to the path. Without a mode it gets the usual one.
fn temporary_file(path: &Path, private: bool) -> Option<(File, PathBuf)> {
  for _ in 0..100 {
    let random = RandomState::new().hash_one(0);
    let suffix = format!(".{:06x}", random & 0xff_ffff);
    let temporary = paths::from_bytes([paths::bytes(path), suffix.as_bytes()].concat());
    let mode = if private { 0o600 } else { 0o666 };
    match OpenOptions::new().write(true).create_new(true).mode(mode).open(&temporary) {
      Ok(file) => return Some((file, temporary)),
      Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
      Err(_) => return None,
    }
  }
  None
}

/// Replaces a file in one step, so that it is never half written.
pub(crate) fn write_file(path: &Path, text: &[u8]) -> bool {
  let real = paths::real_path(path);
  let path = real.as_deref().unwrap_or(path);
  // The new file keeps the permissions of the old one.
  let old = fs::metadata(path).ok().map(|info| info.permissions().mode() & 0o777);
  let Some((mut file, temporary)) = temporary_file(path, old.is_some()) else { return false };
  if let Some(mode) = old {
    let _ = file.set_permissions(Permissions::from_mode(mode));
  }
  let written = file.write_all(text);
  drop(file);
  let ok = written.is_ok() && fs::rename(&temporary, path).is_ok();
  if !ok {
    let _ = fs::remove_file(&temporary);
  }
  ok
}

/// The text of a manifest, up to a zero as in the C.
pub(crate) fn read_text(path: &Path) -> Option<Vec<u8>> {
  let mut text = fs::read(path).ok()?;
  if let Some(end) = text.iter().position(|&c| c == 0) {
    text.truncate(end);
  }
  Some(text)
}

/// Changes only some bytes, so the rest keeps its comments and its format.
pub(crate) fn replace(manifest: &Manifest, offset: usize, length: usize, new: &[u8]) -> bool {
  let Some(all) = read_text(&manifest.file) else { return false };
  let end = offset.checked_add(length);
  let (Some(before), Some(after)) = (all.get(..offset), end.and_then(|end| all.get(end..))) else {
    return false;
  };
  write_file(&manifest.file, &[before, new, after].concat())
}

/// Adds a line after the last dependency, or a table with it at the end.
pub(crate) fn write_dependency(manifest: &Manifest, name: &str, source: &str) -> bool {
  let key = if name.contains('/') { format!("\"{name}\"") } else { name.to_owned() };
  let line = format!("{key} = \"{source}\"\n");
  let last = manifest.entries.iter().rev().filter(|entry| entry.table == b"dependencies");
  let last = last
    .filter_map(Entry::text)
    .map(|value| value.span.offset)
    .next()
    .or_else(|| manifest.header(b"dependencies").map(|header| header.span.offset));
  let Some(text) = read_text(&manifest.file) else { return false };
  let Some(last) = last else {
    let before = if text.last().is_none_or(|&c| c == b'\n') { "\n" } else { "\n\n" };
    let table = format!("{before}[dependencies]\n{line}");
    return replace(manifest, text.len(), 0, table.as_bytes());
  };
  let Some(rest) = text.get(last as usize..) else { return false };
  match rest.iter().position(|&c| c == b'\n') {
    Some(end) => replace(manifest, last as usize + end + 1, 0, line.as_bytes()),
    None => replace(manifest, text.len(), 0, format!("\n{line}").as_bytes()),
  }
}

#[cfg(test)]
mod tests {
  use std::fs::{self, Permissions};
  use std::os::unix::fs::{PermissionsExt, symlink};

  use super::write_file;
  use crate::testing::Folder;

  #[test]
  fn replace_keeps_links_and_permissions() {
    let work = Folder::new("edit");
    work.write("real", "old");
    fs::set_permissions(work.path("real"), Permissions::from_mode(0o640)).unwrap();
    symlink(work.path("real"), work.path("link")).unwrap();
    assert!(write_file(&work.path("link"), b"new"));
    assert!(fs::symlink_metadata(work.path("link")).unwrap().is_symlink());
    assert_eq!(fs::read(work.path("real")).unwrap(), b"new");
    assert_eq!(fs::metadata(work.path("real")).unwrap().permissions().mode() & 0o777, 0o640);
    assert_eq!(fs::read_dir(work.path("")).unwrap().count(), 2);
  }
}
