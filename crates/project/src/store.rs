//! Where packages are stored and how their folders are hashed, copied and
//! deleted. A source is a text such as github:ana/router@3.4.0.

use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use crate::Project;
use crate::paths;
use crate::report::cut;
use crate::sha256::{Sha256, hex};

/// The part of the source with the user, the name and the version.
pub(crate) fn location(source: &str) -> &str {
  source.strip_prefix("github:").unwrap_or(source)
}

/// Where a package is in the vendor of a project.
pub(crate) fn vendored_folder(project: &Path, source: &str) -> PathBuf {
  paths::join(project, format!("vendor/github/{}", location(source)).as_bytes())
}

impl Project {
  /// The file belongs to a package that somebody else wrote.
  pub fn is_downloaded(&self, path: &str) -> bool {
    let Some(path) = paths::real_path(Path::new(path)) else { return false };
    let vendor = self.locked.as_ref().map(|(folder, _)| paths::join(folder, b"vendor"));
    let folders = vendor.iter().chain(&self.cache);
    folders.filter_map(|folder| paths::real_path(folder)).any(|folder| paths::is_inside(&path, &folder))
  }

  /// Where a package is in the cache of the user. None without a home folder.
  pub(crate) fn cached_folder(&self, source: &str, sha: &str) -> Option<PathBuf> {
    let base = self.cache.as_ref()?;
    Some(paths::join(base, format!("github/{}/{sha}", location(source)).as_bytes()))
  }
}

/// Adds every file with its path from the folder.
fn list_files(folder: &Path, inside: &[u8], names: &mut Vec<Vec<u8>>) -> Result<(), String> {
  let unreadable = || "Cannot read the folder of the package".to_owned();
  let open = if inside.is_empty() { folder.to_path_buf() } else { paths::join(folder, inside) };
  for entry in fs::read_dir(open).map_err(|_| unreadable())? {
    let Ok(entry) = entry else { break };
    let own = entry.file_name().into_vec();
    let name = if inside.is_empty() { own } else { [inside, b"/", &own].concat() };
    let Ok(info) = fs::symlink_metadata(paths::join(folder, &name)) else {
      return Err("Cannot read a file of the package".to_owned());
    };
    if info.is_dir() {
      list_files(folder, &name, names)?;
    } else if info.is_file() {
      names.push(name);
    } else {
      let name = cut(&name, 100);
      return Err(format!("A package only has files and folders, and '{name}' is a link"));
    }
  }
  Ok(())
}

fn hash_file(path: &Path) -> io::Result<[u8; 32]> {
  let mut file = File::open(path)?;
  let mut hash = Sha256::new();
  let mut bytes = vec![0; 65536];
  loop {
    let size = match file.read(&mut bytes) {
      Ok(0) => return Ok(hash.finish()),
      Ok(size) => size,
      Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
      Err(error) => return Err(error),
    };
    hash.update(bytes.get(..size).unwrap_or_default());
  }
}

/// The SHA-256 of the names and contents of all the files. Fails with a reason,
/// also if there is something that is not a file or a folder.
pub(crate) fn hash_folder(folder: &Path) -> Result<String, String> {
  let mut names = Vec::new();
  list_files(folder, b"", &mut names)?;
  names.sort();
  let mut all = Sha256::new();
  // The hash of a list with a line for each file, as sha256sum writes it.
  for name in names {
    let one = hash_file(&paths::join(folder, &name)).map_err(|_| "Cannot read a file of the package")?;
    all.update(hex(&one).as_bytes());
    all.update(b"  ");
    all.update(&name);
    // With the zero, so that two lists of names never look the same.
    all.update(&[0]);
  }
  Ok(hex(&all.finish()))
}

/// Deletes what it can and says whether it was everything. It deletes a link and
/// not the folder that it names.
pub(crate) fn remove_folder(folder: &Path) -> bool {
  if folder.is_symlink() {
    return fs::remove_file(folder).is_ok();
  }
  let open = fs::read_dir(folder);
  let mut ok = open.is_ok();
  for entry in open.into_iter().flatten() {
    let Ok(entry) = entry else { break };
    let path = paths::join(folder, &entry.file_name().into_vec());
    ok &= match fs::symlink_metadata(&path) {
      Ok(info) if info.is_dir() => remove_folder(&path),
      Ok(_) => fs::remove_file(&path).is_ok(),
      Err(_) => false,
    };
  }
  fs::remove_dir(folder).is_ok() && ok
}

fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
  let mut input = File::open(from)?;
  let mut output = File::create_new(to)?;
  io::copy(&mut input, &mut output).map(drop)
}

/// Returns false if it fails, after it deletes what it wrote.
pub(crate) fn copy_folder(from: &Path, to: &Path) -> bool {
  let mut names = Vec::new();
  if paths::is_folder(to) || list_files(from, b"", &mut names).is_err() {
    return false;
  }
  let ok = paths::create_folders(to)
    && names.iter().all(|name| {
      let path = paths::join(to, name);
      paths::parent(&path).is_some_and(|above| paths::create_folders(&above))
        && copy_file(&paths::join(from, name), &path).is_ok()
    });
  if !ok {
    remove_folder(to);
  }
  ok
}

#[cfg(test)]
mod tests {
  use std::fs;
  use std::os::unix::fs::symlink;

  use super::{copy_folder, hash_folder, remove_folder};
  use crate::testing::Folder;

  #[test]
  fn hash_copy_and_remove() {
    let work = Folder::new("store");
    let from = work.path("from");
    fs::create_dir_all(from.join("src")).unwrap();
    fs::write(from.join("src/lib.peak"), "x").unwrap();
    let to = work.path("to");
    assert!(copy_folder(&from, &to));
    assert!(!copy_folder(&from, &to));
    assert_eq!(hash_folder(&from), hash_folder(&to));
    symlink("/etc", to.join("link")).unwrap();
    assert_eq!(hash_folder(&to).unwrap_err(), "A package only has files and folders, and 'link' is a link");
    assert!(remove_folder(&to));
    assert!(fs::metadata("/etc").is_ok() && !to.exists());
    let link = work.path("link");
    symlink(&from, &link).unwrap();
    assert!(remove_folder(&link));
    assert!(from.join("src/lib.peak").exists() && !link.is_symlink());
  }
}
