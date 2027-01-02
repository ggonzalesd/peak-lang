//! Finds the file of an import and of a program.

use std::env;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use peak_source::{Result, Span};

use crate::Project;
use crate::lock::read_lock;
use crate::manifest::Manifest;
use crate::paths;
use crate::reader::Word;
use crate::report::{cut, error, name_of, plain, unexplained};
use crate::store::vendored_folder;
use crate::workspace::package_folder;

/// The longest path that the compiler takes.
pub(crate) const LONGEST_PATH: usize = 4095;

fn folder_of(file: &Path) -> Option<PathBuf> {
  paths::real_path(file).and_then(|real| paths::parent(&real))
}

pub(crate) fn shown_path(path: &Path) -> Result<PathBuf> {
  let shown = paths::shown(path);
  if paths::bytes(&shown).len() > LONGEST_PATH {
    return Err(plain("", "C333", "The path is too long"));
  }
  Ok(shown)
}

pub(crate) fn current_folder() -> Option<PathBuf> {
  env::current_dir().ok().and_then(|here| paths::real_path(&here))
}

impl Project {
  /// Says which program the next imports belong to. Its project has the
  /// peak.lock.
  pub fn start(&mut self, path: &Path) {
    self.program = folder_of(path);
    self.locked = None;
  }

  /// Checks that a file is in the package of the importer. Files without a
  /// peak.toml can import any other.
  pub fn same_package(&self, importer: &Path, target: &Path) -> bool {
    let Some(from) = package_folder(folder_of(importer)) else { return true };
    package_folder(folder_of(target)).is_some_and(|to| paths::same(&from, &to))
  }

  /// The folder of the package of a file.
  pub fn package_of(&self, file: &Path) -> Option<PathBuf> {
    package_folder(folder_of(file))
  }

  /// Looks for a package without downloading it.
  fn find_installed(&mut self, manifest: &Manifest, value: &Word, source: &str) -> Result<PathBuf> {
    if self.locked.is_none() {
      // Without a program, the project is the one of the importer.
      let project = package_folder(self.program.clone()).unwrap_or_else(|| manifest.folder.clone());
      let project = self.load_manifest(&project)?;
      let folder = self.lock_folder(&project)?;
      let lock = read_lock(&paths::shown(&paths::join(&folder, b"peak.lock")))?;
      self.locked = Some((folder, lock));
    }
    let Some((folder, lock)) = &self.locked else { return Err(unexplained()) };
    let fail = |message: String| error(&manifest.path, value.span, "C334", message);
    let Some(locked) = lock.find(source) else {
      let file = name_of(&paths::shown(&paths::join(folder, b"peak.lock")));
      let message = format!("'{}' is not in {}. Run 'peak install'", cut(source, 120), cut(&file, 80));
      return Err(fail(message));
    };
    let downloaded = |folder: Option<PathBuf>| {
      folder.and_then(|folder| paths::real_path(&folder)).filter(|real| paths::exists(real, "peak.toml"))
    };
    downloaded(Some(vendored_folder(folder, source)))
      .or_else(|| downloaded(self.cached_folder(source, &locked.sha)))
      .ok_or_else(|| fail(format!("'{}' is not downloaded. Run 'peak install'", cut(source, 150))))
  }

  /// Finds the file of an import by the name of a package or by an alias, such
  /// as "users" or "@/config.peak". The result is a path to show. None if no
  /// peak.toml applies.
  pub fn resolve_import(&mut self, importer: &str, name: &str) -> Result<Option<PathBuf>> {
    let Some(folder) = package_folder(folder_of(Path::new(importer))) else { return Ok(None) };
    let manifest = self.load_manifest(&folder)?;
    let start = name.split('/').next().unwrap_or_default();
    let fail = |message: String| plain("", "C333", message);
    if name.starts_with('@') {
      return resolve_alias(&manifest, name, start).map(Some);
    }
    let whole = start.len() == name.len();
    let Some(entry) = manifest.find(b"dependencies", name.as_bytes()) else {
      return Err(fail(if !whole && manifest.find(b"dependencies", start.as_bytes()).is_some() {
        let start = cut(start, 150);
        format!("A package only shows what its src/lib.peak exports. Import \"{start}\"")
      } else {
        format!("'{}' is not in [dependencies] of {}", cut(name, 100), cut(&manifest.path, 100))
      }));
    };
    let target = self.find_dependency(&manifest, entry, &mut Project::find_installed)?;
    if !paths::exists(&target.folder, "src/lib.peak") {
      let name = cut(target.name.as_deref().unwrap_or_default(), 100);
      return Err(fail(format!("The package '{name}' has no src/lib.peak")));
    }
    shown_path(&paths::join(&target.folder, b"src/lib.peak")).map(Some)
  }

  /// Finds the src/main.peak of a member of the workspace, or of the package of
  /// the current folder without a name.
  pub fn find_program(&mut self, member: Option<&str>) -> Result<PathBuf> {
    let manifest = self.program_manifest(member)?;
    shown_path(&paths::join(&manifest.folder, b"src/main.peak"))
  }

  pub(crate) fn program_manifest(&mut self, member: Option<&str>) -> Result<Rc<Manifest>> {
    let Some(folder) = package_folder(current_folder()) else {
      return Err(plain("peak", "C333", "There is no peak.toml here. Create one with 'peak init'"));
    };
    let mut manifest = self.load_manifest(&folder)?;
    if member.is_some() || manifest.name.is_none() {
      manifest = self.choose_program(&manifest, member)?;
    }
    if !paths::exists(&manifest.folder, "src/main.peak") {
      let name = cut(manifest.name.as_deref().unwrap_or_default(), 150);
      let message = format!("The package '{name}' has no src/main.peak");
      return Err(error(&manifest.path, Span::default(), "C333", message));
    }
    Ok(manifest)
  }

  fn choose_program(&mut self, manifest: &Rc<Manifest>, member: Option<&str>) -> Result<Rc<Manifest>> {
    let Some(workspace) = self.find_workspace(manifest)? else {
      let message = match member {
        Some(_) => "This package is not a member of a workspace",
        None => "There is no [package] to run",
      };
      return Err(plain(&manifest.path, "C333", message));
    };
    let fail = |message: String| plain(&workspace.root.path, "C333", message);
    if let Some(name) = member {
      let message = || format!("The workspace has no member '{}'", cut(name, 150));
      return workspace.member(name.as_bytes()).cloned().ok_or_else(|| fail(message()));
    }
    let programs: Vec<_> =
      workspace.members.iter().filter(|item| paths::exists(&item.folder, "src/main.peak")).collect();
    match programs.as_slice() {
      [] => Err(fail("No member has a src/main.peak".to_owned())),
      [only] => Ok(Rc::clone(only)),
      _ => {
        let names: Vec<&str> = programs.iter().filter_map(|item| item.name.as_deref()).collect();
        Err(fail(format!("Choose what to run: {}", cut(names.join(", "), 200))))
      }
    }
  }
}

fn resolve_alias(manifest: &Manifest, name: &str, start: &str) -> Result<PathBuf> {
  let fail = |message: String| plain("", "C333", message);
  let Some(alias) = manifest.find_text(b"aliases", start.as_bytes()) else {
    let (start, path) = (cut(start, 100), cut(&manifest.path, 100));
    return Err(fail(format!("'{start}' is not in [aliases] of {path}")));
  };
  let rest = name.get(start.len()..).unwrap_or_default();
  // The value starts with "./".
  let inside = alias.text.get(2..).unwrap_or_default();
  let mut target = paths::join(&manifest.folder, &[inside, rest.as_bytes()].concat());
  // The compiler follows the same rule in the paths with a slash.
  if rest.is_empty() {
    if paths::bytes(&target).len() < 5 || !paths::bytes(&target).ends_with(b".peak") {
      target = paths::join(&target, b"index.peak");
    }
    if !target.try_exists().unwrap_or(false) {
      let shown = cut(paths::bytes(&paths::shown(&target)), 150);
      return Err(fail(format!("Cannot open '{shown}', which is '{}'", cut(name, 60))));
    }
  }
  shown_path(&target)
}
