//! Opens the files of a program for the compiler.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use peak_source::{Diagnostic, Loader, OpenError, Source};

use crate::Project;
use crate::paths;
use crate::report::{name_of, plain};
use crate::resolve::LONGEST_PATH;

/// The files of the computer, with the packages of a project.
#[derive(Default)]
pub struct Files {
  pub project: Project,
  /// Texts that replace the ones on the disk, by the identity of their files.
  /// An editor has them before they are saved.
  pub unsaved: HashMap<String, Arc<str>>,
}

impl Files {
  pub fn new(project: Project) -> Self {
    Self { project, unsaved: HashMap::new() }
  }

  pub fn open_root(&mut self, path: &str) -> Result<Source, OpenError> {
    self.project.start(Path::new(path));
    let file = File::open(path).map_err(|_| OpenError::Missing)?;
    self.read(file, path.to_owned())
  }

  fn read(&self, mut file: File, path: String) -> Result<Source, OpenError> {
    let identity = identity(&path);
    let mut text = Vec::new();
    if let Some(unsaved) = self.unsaved.get(&identity) {
      text.extend_from_slice(unsaved.as_bytes());
    } else {
      file.read_to_end(&mut text).map_err(|_| OpenError::Unreadable)?;
    }
    Ok(Source { path, identity, text, tests: false, open_end: false })
  }
}

/// The same text for every path of a file.
pub fn identity(path: &str) -> String {
  paths::real_path(Path::new(path)).map_or_else(|| path.to_owned(), |real| name_of(&real))
}

impl Loader for Files {
  fn open(&mut self, importer: &str, path: &str) -> Result<Source, OpenError> {
    let by_alias = path.starts_with('@');
    let relative = path.starts_with("./") || path.starts_with("../");
    let path = if relative {
      let folder = importer.rfind('/').and_then(|slash| importer.get(..=slash)).unwrap_or_default();
      let mut rest = path;
      while let Some(shorter) = rest.strip_prefix("./") {
        rest = shorter;
      }
      format!("{folder}{rest}")
    } else {
      match self.project.resolve_import(importer, path) {
        Ok(Some(found)) => name_of(&found),
        Ok(None) => return Err(OpenError::Missing),
        Err(error) => return Err(OpenError::Explained(error)),
      }
    };
    if path.len() > LONGEST_PATH {
      return Err(OpenError::Missing);
    }
    let file = File::open(&path).map_err(|_| OpenError::Missing)?;
    if (relative || by_alias) && !self.project.same_package(Path::new(importer), Path::new(&path)) {
      let message = "This file is in another package. Import the package by its name";
      return Err(OpenError::Explained(plain("", "C333", message)));
    }
    self.read(file, path)
  }

  fn library(&mut self, path: &str, name: &str) -> Result<String, Box<Diagnostic>> {
    self.project.library(Path::new(path), name)
  }

  fn package(&self, path: &str) -> String {
    self.project.package_of(Path::new(path)).map(|folder| name_of(&folder)).unwrap_or_default()
  }
}

#[cfg(test)]
mod tests {
  use peak_source::{Loader, OpenError};

  use super::Files;
  use crate::Project;
  use crate::testing::Folder;

  #[test]
  fn imports_of_a_package() {
    let work = Folder::new("files");
    work.write("a/peak.toml", "[package]\nname = \"a\"\n[dependencies]\nb = \"path:../b\"\n");
    work.write("a/src/main.peak", "main");
    work.write("b/peak.toml", "[package]\nname = \"b\"\n");
    work.write("b/src/lib.peak", "lib");
    let mut files = Files::new(Project::with_cache(None));
    let root = files.open_root(work.path("a/src/main.peak").to_str().unwrap()).unwrap();
    assert_eq!(files.open(&root.path, "b").unwrap().text, b"lib");
    assert_eq!(files.open(&root.path, "./main.peak").unwrap().identity, root.identity);
    files.unsaved.insert(root.identity.clone(), "new".into());
    assert_eq!(files.open(&root.path, "./main.peak").unwrap().text, b"new");
    assert!(matches!(files.open(&root.path, "./none.peak"), Err(OpenError::Missing)));
    for (import, message) in
      [("../../b/src/lib.peak", "This file is in another package"), ("c", "'c' is not in")]
    {
      let Err(OpenError::Explained(error)) = files.open(&root.path, import) else { panic!("{import}") };
      assert!(error.message.starts_with(message) && error.path.is_empty(), "{error}");
    }
  }
}
