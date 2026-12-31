//! The commands that change the dependencies of a peak.toml.

use std::io::Write;
use std::rc::Rc;

use peak_source::{Diagnostic, Result, Span};

use crate::Project;
use crate::edit::{read_text, replace, write_dependency, write_file};
use crate::git::latest_version;
use crate::install::no_project;
use crate::manifest::{Entry, Manifest};
use crate::names::{Spec, is_github, is_newer, is_package_name, source_problem};
use crate::paths;
use crate::report::{cut, error, plain, unexplained};
use crate::resolve::current_folder;
use crate::workspace::package_folder;

fn refuse(message: impl AsRef<str>) -> Box<Diagnostic> {
  plain("peak", "C334", message)
}

fn cannot_write(manifest: &Manifest) -> Box<Diagnostic> {
  plain(&manifest.path, "C334", "Cannot write this file")
}

/// The source with its latest version if it has none, after checking it.
fn complete_source(source: &str, name: Option<&str>) -> Result<String> {
  let mut source = source.to_owned();
  if matches!(Spec::of(source.as_bytes()), Some(Spec::Github(place)) if is_github(place, false)) {
    let version = latest_version(&source).map_err(|reason| refuse(cut(reason, 250)))?;
    source = format!("{source}@{version}");
  }
  if let Some(problem) = source_problem(source.as_bytes(), false) {
    return Err(refuse(problem));
  }
  if source.starts_with("catalog:") && name.is_none() {
    return Err(refuse("Write its name in the catalog, as in peak add catalog: --as router"));
  }
  if name.is_none() && source == "workspace:" {
    return Err(refuse("Write the name of the member, as in peak add workspace:users"));
  }
  Ok(source)
}

impl Project {
  /// The name that the package of a source has.
  fn name_of_package(&mut self, manifest: &Manifest, source: &str) -> Result<String> {
    match Spec::of(source.as_bytes()) {
      Some(Spec::Workspace(name)) => Ok(String::from_utf8_lossy(name).into_owned()),
      Some(Spec::Github(_)) => {
        let added = self.added.as_ref().ok_or_else(unexplained)?;
        let folder = self.cached_folder(source, &added.sha);
        let folder = folder.and_then(|folder| paths::real_path(&folder)).ok_or_else(unexplained)?;
        self.isolate(&folder);
        self.load_manifest(&folder)?.name.clone().ok_or_else(unexplained)
      }
      _ => {
        let relative = source.strip_prefix("path:").unwrap_or_default();
        let folder = paths::real_path(&paths::join(&manifest.folder, relative.as_bytes()));
        let target = match folder.filter(|folder| paths::exists(folder, "peak.toml")) {
          Some(folder) => self.load_manifest(&folder)?.name.clone(),
          None => None,
        };
        target.ok_or_else(|| refuse(format!("The folder '{}' has no package", cut(relative, 150))))
      }
    }
  }

  /// Adds a dependency to peak.toml. Without a name it uses the one of the
  /// package.
  pub fn add(&mut self, source: &str, name: Option<&str>, out: &mut dyn Write) -> Result<()> {
    let folder = package_folder(current_folder()).ok_or_else(no_project)?;
    let manifest = self.load_manifest(&folder)?;
    if manifest.name.is_none() {
      let message = "There is no [package] here. Go to the folder of the one that needs it";
      return Err(plain(&manifest.path, "C333", message));
    }
    let source = complete_source(source, name)?;
    if source.starts_with("github:") {
      let (added, _) = self
        .download(&source, None)
        .map_err(|reason| refuse(format!("{}: {}", cut(&source, 90), cut(reason, 160))))?;
      self.added = Some(added);
    }
    let name = match name {
      Some(name) => name.to_owned(),
      None => self.name_of_package(&manifest, &source)?,
    };
    if !is_package_name(name.as_bytes()) {
      return Err(refuse(format!("'{}' is not a valid name", cut(&name, 100))));
    }
    self.write_and_install(&manifest, &name, &source, out)
  }

  fn write_and_install(
    &mut self,
    manifest: &Manifest,
    name: &str,
    source: &str,
    out: &mut dyn Write,
  ) -> Result<()> {
    let entry = manifest.find(b"dependencies", name.as_bytes());
    if let Some(entry) = entry
      && entry.text().is_some_and(|value| value.text != source.as_bytes())
    {
      let message = format!("'{}' already exists. Choose another name with --as", cut(name, 100));
      return Err(error(&manifest.path, entry.key.span, "C334", message));
    }
    let existed = entry.is_some();
    let before = read_text(&manifest.file).ok_or_else(|| cannot_write(manifest))?;
    if !existed && !write_dependency(manifest, name, source) {
      return Err(cannot_write(manifest));
    }
    self.forget_manifests();
    if let Err(mut problem) = self.install_project(false, out) {
      // Leave the manifest as it was, so that the project still works.
      if !existed {
        write_file(&manifest.file, &before);
        // The error can point to the line that is not there any more.
        if problem.path == manifest.path {
          problem.span = Span::default();
          "peak".clone_into(&mut problem.path);
        }
      }
      return Err(problem);
    }
    let done = if existed { "Already there:" } else { "Added" };
    let _ = writeln!(out, "{done} {name} = \"{source}\"");
    Ok(())
  }

  /// Changes one dependency, or all of them, to the latest version.
  pub fn update(&mut self, name: Option<&str>, out: &mut dyn Write) -> Result<()> {
    let (root, members) = self.open_project()?;
    let others = members.iter().filter(|member| !Rc::ptr_eq(member, &root));
    let (mut found, mut changes) = (false, 0);
    for manifest in std::iter::once(&root).chain(others) {
      update_manifest(manifest, name, &mut found, &mut changes, out)?;
    }
    if let Some(name) = name
      && !found
    {
      let message = format!("No package has the dependency '{}'", cut(name, 100));
      return Err(plain(&root.path, "C333", message));
    }
    self.forget_manifests();
    self.install_project(false, out)?;
    if changes == 0 {
      let _ = writeln!(out, "Everything has its latest version");
    }
    Ok(())
  }
}

/// Changes the sources of a manifest from the last one to the first one, so
/// that the positions of the others stay the same.
fn update_manifest(
  manifest: &Manifest,
  name: Option<&str>,
  found: &mut bool,
  changes: &mut usize,
  out: &mut dyn Write,
) -> Result<()> {
  let dependencies = manifest.entries.iter().rev().filter(|entry| {
    let wanted = name.is_none_or(|name| entry.key.text == name.as_bytes());
    wanted && (entry.table == b"dependencies" || entry.table.starts_with(b"catalog"))
  });
  for (entry, value) in dependencies.filter_map(|entry| Some((entry, Entry::text(entry)?))) {
    *found = true;
    let source = String::from_utf8_lossy(&value.text);
    if !source.starts_with("github:") {
      continue;
    }
    let version = latest_version(&source)
      .map_err(|reason| error(&manifest.path, value.span, "C334", cut(reason, 250)))?;
    let Some((start, current)) = source.split_once('@') else { continue };
    if !is_newer(version.as_bytes(), current.as_bytes()) {
      continue;
    }
    let text = format!("\"{start}@{version}\"");
    if !replace(manifest, value.span.offset as usize, value.span.length as usize, text.as_bytes()) {
      return Err(cannot_write(manifest));
    }
    let breaks = version.split('.').next() != current.split('.').next();
    let warning = if breaks { ", which can break programs" } else { "" };
    let key = String::from_utf8_lossy(&entry.key.text);
    let _ = writeln!(out, "{key} {current} -> {version}{warning} ({})", manifest.path);
    *changes += 1;
  }
  Ok(())
}
