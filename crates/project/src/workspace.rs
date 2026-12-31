//! Loads manifests and follows them: workspaces, their members and the sources
//! of dependencies.

use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use peak_source::{Result, Span};

use crate::Project;
use crate::manifest::{Entry, Manifest, Value, read_manifest};
use crate::names::Spec;
use crate::paths;
use crate::reader::Word;
use crate::report::{cut, error, unexplained};

/// Finds the folder of a package from GitHub, for the manifest and the value
/// that ask for it and the whole source.
pub(crate) type FindSource<'a> = dyn FnMut(&mut Project, &Manifest, &Word, &str) -> Result<PathBuf> + 'a;

pub(crate) struct Workspace {
  pub(crate) root: Rc<Manifest>,
  pub(crate) members: Vec<Rc<Manifest>>,
}

impl Workspace {
  pub(crate) fn member(&self, name: &[u8]) -> Option<&Rc<Manifest>> {
    find_member(&self.members, name)
  }
}

fn find_member<'a>(members: &'a [Rc<Manifest>], name: &[u8]) -> Option<&'a Rc<Manifest>> {
  members.iter().find(|member| member.name.as_ref().is_some_and(|own| own.as_bytes() == name))
}

/// The nearest folder with a peak.toml.
pub(crate) fn package_folder(folder: Option<PathBuf>) -> Option<PathBuf> {
  let mut folder = folder?;
  while !paths::exists(&folder, "peak.toml") {
    folder = paths::parent(&folder)?;
  }
  Some(folder)
}

/// The names in a folder where a member can be, in order.
fn subfolders(folder: &Path) -> Option<Vec<Vec<u8>>> {
  let mut names = Vec::new();
  for entry in fs::read_dir(folder).ok()? {
    let name = entry.ok()?.file_name().into_vec();
    if name.first() != Some(&b'.') && name != b"vendor" {
      names.push(name);
    }
  }
  names.sort();
  Some(names)
}

impl Project {
  pub(crate) fn load_manifest(&mut self, folder: &Path) -> Result<Rc<Manifest>> {
    if let Some(found) = self.manifests.iter().find(|item| paths::same(&item.folder, folder)) {
      return Ok(Rc::clone(found));
    }
    let base = if folder.as_os_str() == "/" { Path::new("") } else { folder };
    let file = paths::shown(&paths::join(base, b"peak.toml"));
    let manifest = Rc::new(read_manifest(folder, file)?);
    self.manifests.push(Rc::clone(&manifest));
    Ok(manifest)
  }

  /// The next calls read the files again.
  pub(crate) fn forget_manifests(&mut self) {
    self.manifests.clear();
    self.locked = None;
  }

  pub(crate) fn isolate(&mut self, folder: &Path) {
    self.isolated.push(folder.to_path_buf());
  }

  fn isolated_folder(&self, path: &Path) -> Option<PathBuf> {
    self.isolated.iter().rev().find(|folder| paths::is_inside(path, folder)).cloned()
  }

  fn add_member(
    &mut self,
    root: &Manifest,
    pattern: Span,
    folder: Option<&Path>,
    members: &mut Vec<Rc<Manifest>>,
  ) -> Result<()> {
    let Some(folder) = folder else { return Err(unexplained()) };
    let member = self.load_manifest(folder)?;
    let Some(name) = &member.name else {
      let message = format!("{} needs a [package]", cut(&member.path, 150));
      return Err(error(&root.path, pattern, "C334", message));
    };
    for other in members.iter() {
      if Rc::ptr_eq(other, &member) {
        return Ok(());
      }
      if other.name.as_ref() == Some(name) {
        let span = member.find_text(b"package", b"name").map(|word| word.span).unwrap_or_default();
        let message = format!("{} has the same name", cut(&other.path, 150));
        return Err(error(&member.path, span, "C334", message));
      }
    }
    members.push(member);
    Ok(())
  }

  fn find_members(&mut self, root: &Rc<Manifest>) -> Result<Vec<Rc<Manifest>>> {
    let Some(Entry { key, value: Value::List(patterns), .. }) = root.find(b"workspace", b"members") else {
      return Err(unexplained());
    };
    let mut members = Vec::new();
    if root.name.is_some() {
      self.add_member(root, key.span, Some(&root.folder), &mut members)?;
    }
    for pattern in patterns {
      let star = pattern.text.iter().position(|&c| c == b'*');
      let prefix = pattern.text.get(..star.unwrap_or(pattern.text.len())).unwrap_or_default();
      let folder = paths::join(&root.folder, prefix);
      let fail = |message: String| error(&root.path, pattern.span, "C334", message);
      if star.is_none() {
        if !paths::exists(&folder, "peak.toml") {
          let message = format!("The folder '{}' has no peak.toml", cut(&pattern.text, 150));
          return Err(fail(message));
        }
        self.add_member(root, pattern.span, paths::real_path(&folder).as_deref(), &mut members)?;
        continue;
      }
      let Some(names) = subfolders(&folder) else {
        return Err(fail(format!("Cannot read the folder of '{}'", cut(&pattern.text, 150))));
      };
      for name in names {
        let child = paths::from_bytes([paths::bytes(&folder), &name].concat());
        if paths::exists(&child, "peak.toml") {
          self.add_member(root, pattern.span, paths::real_path(&child).as_deref(), &mut members)?;
        }
      }
    }
    Ok(members)
  }

  /// The workspace of a package can be the package itself. None if there is
  /// none, or if the package is not one of its members.
  pub(crate) fn find_workspace(&mut self, manifest: &Rc<Manifest>) -> Result<Option<Workspace>> {
    let limit = self.isolated_folder(&manifest.folder);
    let mut folder = package_folder(Some(manifest.folder.clone()));
    while let Some(current) = folder {
      if limit.as_ref().is_some_and(|limit| !paths::is_inside(&current, limit)) {
        break;
      }
      let root = self.load_manifest(&current)?;
      if root.is_workspace() {
        let members = self.find_members(&root)?;
        let found = Rc::ptr_eq(manifest, &root) || members.iter().any(|item| Rc::ptr_eq(item, manifest));
        return Ok(found.then_some(Workspace { root, members }));
      }
      folder = package_folder(paths::parent(&current));
    }
    Ok(None)
  }

  /// The folder of the peak.lock for a package: its workspace, or its own.
  pub(crate) fn lock_folder(&mut self, manifest: &Rc<Manifest>) -> Result<PathBuf> {
    let workspace = self.find_workspace(manifest)?;
    Ok(workspace.map_or_else(|| manifest.folder.clone(), |found| found.root.folder.clone()))
  }

  /// Follows the source of a dependency to the manifest of its package.
  pub(crate) fn find_dependency(
    &mut self,
    manifest: &Rc<Manifest>,
    entry: &Entry,
    find: &mut FindSource,
  ) -> Result<Rc<Manifest>> {
    let Some(value) = entry.text() else { return Err(unexplained()) };
    let name = entry.key.text.as_slice();
    let fail = |from: &Manifest, span: Span, message: String| error(&from.path, span, "C334", message);
    let (mut from, mut chosen) = (Rc::clone(manifest), value.clone());
    let spec = Spec::of(&value.text);
    if let Some(Spec::Workspace(wanted) | Spec::Catalog(wanted)) = spec {
      let Some(workspace) = self.find_workspace(manifest)? else {
        let message = "This package is not a member of a workspace".to_owned();
        return Err(fail(manifest, value.span, message));
      };
      if matches!(Spec::of(&value.text), Some(Spec::Workspace(_))) {
        let wanted = if wanted.is_empty() { name } else { wanted };
        let message = || format!("The workspace has no member '{}'", cut(wanted, 150));
        return workspace.member(wanted).cloned().ok_or_else(|| fail(manifest, value.span, message()));
      }
      let table = if wanted.is_empty() { b"catalog".to_vec() } else { [b"catalogs.", wanted].concat() };
      let Some(found) = workspace.root.find_text(&table, name) else {
        let (name, table) = (cut(name, 60), cut(&table, 60));
        let message = format!("'{name}' is not in [{table}] of {}", cut(&workspace.root.path, 100));
        return Err(fail(manifest, value.span, message));
      };
      chosen = found.clone();
      from = Rc::clone(&workspace.root);
    }
    let folder = match Spec::of(&chosen.text) {
      Some(Spec::Github(_)) => {
        let source = String::from_utf8_lossy(&chosen.text).into_owned();
        let folder = find(self, &from, &chosen, &source)?;
        self.isolate(&folder);
        folder
      }
      spec => {
        // A catalog only has github: and path:, so this is a path.
        let Some(Spec::Path(relative)) = spec else { return Err(unexplained()) };
        self.local_folder(&from, chosen.span, relative)?
      }
    };
    let target = self.load_manifest(&folder)?;
    if target.name.is_none() {
      let message = format!("{} needs a [package]", cut(&target.path, 150));
      return Err(fail(&from, chosen.span, message));
    }
    Ok(target)
  }

  fn local_folder(&self, manifest: &Manifest, span: Span, relative: &[u8]) -> Result<PathBuf> {
    let limit = self.isolated_folder(&manifest.folder);
    let folder = paths::real_path(&paths::join(&manifest.folder, relative));
    let fail = |what: &str| {
      let message = format!("The folder '{}' {what}", cut(relative, 150));
      error(&manifest.path, span, "C334", message)
    };
    if let (Some(folder), Some(limit)) = (&folder, &limit)
      && !paths::is_inside(folder, limit)
    {
      return Err(fail("is outside the package"));
    }
    folder.filter(|folder| paths::exists(folder, "peak.toml")).ok_or_else(|| fail("has no peak.toml"))
  }
}
