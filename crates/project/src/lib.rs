//! Finds the packages of a program: peak.toml, peak.lock, workspaces, the
//! cache and the commands that change them.

mod add;
mod checks;
mod create;
mod edit;
mod files;
mod git;
mod install;
mod lock;
mod manifest;
mod names;
mod paths;
mod reader;
mod report;
mod resolve;
mod sha256;
mod store;
#[cfg(test)]
mod testing;
mod workspace;

pub use create::create_package;
pub use files::{Files, identity};

use std::env;
use std::path::PathBuf;
use std::rc::Rc;

use lock::{Lock, Locked};
use manifest::Manifest;

/// Everything that is remembered between calls. Paths are absolute and without
/// links, except the ones that are shown.
pub struct Project {
  /// The cache of the user. None without a home folder.
  cache: Option<PathBuf>,
  manifests: Vec<Rc<Manifest>>,
  /// A package inside one of these folders cannot see what is outside.
  isolated: Vec<PathBuf>,
  /// The folder of the program, whose project has the peak.lock.
  program: Option<PathBuf>,
  /// The folder of the peak.lock and its content, once something needs it.
  locked: Option<(PathBuf, Lock)>,
  /// The package that add has just downloaded.
  added: Option<Locked>,
}

impl Project {
  /// The cache is the one that the environment of the user says.
  pub fn new() -> Self {
    let absolute = |name| env::var_os(name).map(PathBuf::from).filter(|path| path.has_root());
    let cache = absolute("XDG_CACHE_HOME")
      .map(|base| paths::join(&base, b"peak"))
      .or_else(|| absolute("HOME").map(|home| paths::join(&home, b".cache/peak")));
    Self::with_cache(cache)
  }

  /// Stores the packages in this folder, or nowhere.
  pub fn with_cache(cache: Option<PathBuf>) -> Self {
    Self { cache, manifests: Vec::new(), isolated: Vec::new(), program: None, locked: None, added: None }
  }
}

impl Default for Project {
  fn default() -> Self {
    Self::new()
  }
}
