//! Installs and vendors the packages of a project, and writes its peak.lock.

use std::fs;
use std::io::Write;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use peak_source::Result;

use crate::Project;
use crate::edit::write_file;
use crate::lock::{Lock, Locked, read_lock};
use crate::manifest::Manifest;
use crate::paths;
use crate::reader::Word;
use crate::report::{cut, error, name_of, plain, unexplained};
use crate::resolve::current_folder;
use crate::store::{copy_folder, hash_folder, remove_folder, vendored_folder};
use crate::workspace::package_folder;

/// What peak.lock had, and what the packages of the project need now.
pub(crate) struct Installation {
  /// The folder of the peak.lock.
  project: PathBuf,
  old: Lock,
  needed: Lock,
  /// Nothing can be added to peak.lock.
  frozen: bool,
}

pub(crate) fn no_project() -> Box<peak_source::Diagnostic> {
  plain("peak", "C333", "There is no peak.toml here. Create one with 'peak init'")
}

/// Checks every byte of a stored package. False if it is not there.
fn is_intact(folder: &Path, locked: &Locked) -> bool {
  paths::exists(folder, "peak.toml") && hash_folder(folder).is_ok_and(|sha| sha == locked.sha)
}

fn lock_path(project: &Path) -> PathBuf {
  paths::shown(&paths::join(project, b"peak.lock"))
}

fn count_packages(out: &mut dyn Write, count: usize, text: &str) {
  let _ = writeln!(out, "{count} package{} {text}", if count == 1 { "" } else { "s" });
}

fn visible_names(folder: &Path) -> Vec<Vec<u8>> {
  let entries = fs::read_dir(folder).and_then(Iterator::collect::<std::io::Result<Vec<_>>>);
  let mut names: Vec<Vec<u8>> =
    entries.unwrap_or_default().iter().map(|e| e.file_name().into_vec()).collect();
  names.retain(|name| name.first() != Some(&b'.'));
  names.sort();
  names
}

/// Shows what is in vendor/github and no package uses.
fn show_unused(out: &mut dyn Write, folder: &Path, needed: &Lock) {
  for user in visible_names(folder) {
    let users = paths::join(folder, &user);
    for name in visible_names(&users) {
      let source = [b"github:", user.as_slice(), b"/", &name].concat();
      if !needed.items.iter().any(|item| item.source.as_bytes() == source) {
        let path = paths::shown(&paths::join(&users, &name));
        let _ = out.write_all(&[b"Nothing uses ", paths::bytes(&path), b". You can delete it\n"].concat());
      }
    }
  }
}

impl Project {
  /// Finds the manifests of the project: the workspace and its members, or the
  /// package alone.
  pub(crate) fn open_project(&mut self) -> Result<(Rc<Manifest>, Vec<Rc<Manifest>>)> {
    let folder = package_folder(current_folder()).ok_or_else(no_project)?;
    let manifest = self.load_manifest(&folder)?;
    Ok(match self.find_workspace(&manifest)? {
      Some(workspace) => (workspace.root, workspace.members),
      None => (Rc::clone(&manifest), vec![manifest]),
    })
  }

  /// The folder of a package that the project needs, after it is in the cache.
  fn fetch(
    &mut self,
    run: &mut Installation,
    (manifest, value, source): (&Manifest, &Word, &str),
    out: &mut dyn Write,
  ) -> Result<PathBuf> {
    let real = |folder: Option<PathBuf>| folder.and_then(|f| paths::real_path(&f)).ok_or_else(unexplained);
    if let Some(locked) = run.needed.find(source) {
      // It stays in vendor if it could not be copied to the cache.
      let cached = self.cached_folder(source, &locked.sha).filter(|folder| paths::is_folder(folder));
      return real(cached.or_else(|| Some(vendored_folder(&run.project, source))));
    }
    let fail = |reason: &str| {
      let message = format!("{}: {}", cut(source, 90), cut(reason, 160));
      error(&manifest.path, value.span, "C334", message)
    };
    let locked = run.old.find(source);
    if locked.is_none() && run.frozen {
      return Err(fail("It is not in peak.lock. Run 'peak install' and save the file"));
    }
    let cached = locked.and_then(|locked| self.cached_folder(source, &locked.sha));
    let vendor = vendored_folder(&run.project, source);
    let added = self.added.as_ref().filter(|added| locked.is_none() && added.source == source);
    let (found, folder) = if let Some(added) = added {
      let _ = writeln!(out, "Downloaded {source}");
      (added.clone(), self.cached_folder(source, &added.sha))
    } else if let Some(locked) = locked
      && cached.as_deref().is_some_and(|folder| is_intact(folder, locked))
    {
      (locked.clone(), cached)
    } else if let Some(locked) = locked
      && is_intact(&vendor, locked)
    {
      // Works without a network when the project has vendor.
      let copy = cached.filter(|copy| !paths::is_folder(copy) && copy_folder(&vendor, copy));
      (locked.clone(), Some(copy.unwrap_or(vendor)))
    } else {
      // A file of the cache changed, so download the package again.
      if cached.is_some_and(|folder| paths::is_folder(&folder) && !remove_folder(&folder)) {
        return Err(fail("Cannot write in the cache"));
      }
      // Git writes its errors, which go after what is already written.
      let _ = out.flush();
      let (found, folder) = self.download(source, locked).map_err(|reason| fail(&reason))?;
      let _ = writeln!(out, "Downloaded {source}");
      (found, Some(folder))
    };
    run.needed.items.push(found);
    real(folder)
  }

  /// Installs what a package needs, and what those need.
  fn visit(
    &mut self,
    run: &mut Installation,
    manifest: &Rc<Manifest>,
    visited: &mut Vec<Rc<Manifest>>,
    out: &mut dyn Write,
  ) -> Result<()> {
    if visited.iter().any(|item| Rc::ptr_eq(item, manifest)) {
      return Ok(());
    }
    visited.push(Rc::clone(manifest));
    for entry in manifest.entries.iter().filter(|entry| entry.table == b"dependencies") {
      let target = self.find_dependency(manifest, entry, &mut |project, from, value, source| {
        project.fetch(run, (from, value, source), out)
      })?;
      self.visit(run, &target, visited, out)?;
    }
    Ok(())
  }

  fn save_lock(&self, run: &mut Installation) -> Result<()> {
    run.needed.items.sort_by(|a, b| a.source.cmp(&b.source));
    let new = run.needed.items.iter().any(|item| run.old.find(&item.source).is_none());
    if !new && run.needed.items.len() == run.old.items.len() {
      return Ok(());
    }
    let path = lock_path(&run.project);
    if run.frozen {
      let message = "It has packages that nothing uses. Run 'peak install' and save the file";
      return Err(plain(name_of(&path), "C334", message));
    }
    if !write_file(&path, run.needed.text().as_bytes()) {
      return Err(plain(name_of(&path), "C334", "Cannot write this file"));
    }
    Ok(())
  }

  pub(crate) fn install_project(&mut self, frozen: bool, out: &mut dyn Write) -> Result<Installation> {
    let (root, members) = self.open_project()?;
    let project = root.folder.clone();
    let old = read_lock(&lock_path(&project))?;
    let mut run = Installation { project, old, needed: Lock::default(), frozen };
    let mut visited = Vec::new();
    for manifest in std::iter::once(&root).chain(&members) {
      self.visit(&mut run, manifest, &mut visited, out)?;
    }
    self.save_lock(&mut run)?;
    Ok(run)
  }

  /// Downloads what peak.lock says and adds what it does not have. With frozen,
  /// it is an error if peak.lock has to change.
  pub fn install(&mut self, frozen: bool, out: &mut dyn Write) -> Result<()> {
    let run = self.install_project(frozen, out)?;
    // A program uses vendor before the cache.
    for item in &run.needed.items {
      let folder = vendored_folder(&run.project, &item.source);
      if paths::is_folder(&folder) && !is_intact(&folder, item) {
        let message = "Its content does not have the sha256 of peak.lock";
        return Err(plain(name_of(&paths::shown(&folder)), "C334", message));
      }
    }
    count_packages(out, run.needed.items.len(), "ready");
    Ok(())
  }

  /// Copies the packages to the vendor folder.
  pub fn vendor(&mut self, out: &mut dyn Write) -> Result<()> {
    let run = self.install_project(false, out)?;
    for item in &run.needed.items {
      let folder = vendored_folder(&run.project, &item.source);
      if is_intact(&folder, item) {
        continue;
      }
      let fail = |message| plain(name_of(&paths::shown(&folder)), "C334", message);
      // Someone could have changed it on purpose.
      if paths::is_folder(&folder) {
        return Err(fail("This package has changes. Delete the folder to copy it again"));
      }
      let cached = self.cached_folder(&item.source, &item.sha);
      if !cached.is_some_and(|cached| copy_folder(&cached, &folder)) {
        return Err(fail("Cannot write this folder"));
      }
    }
    count_packages(out, run.needed.items.len(), "in vendor");
    show_unused(out, &paths::join(&run.project, b"vendor/github"), &run.needed);
    Ok(())
  }
}
