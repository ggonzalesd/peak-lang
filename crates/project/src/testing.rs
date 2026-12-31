//! A folder for a test, which is deleted at the end.

use std::fs;
use std::path::PathBuf;
use std::{env, process};

pub(crate) struct Folder(PathBuf);

impl Folder {
  pub(crate) fn new(name: &str) -> Self {
    let path = env::temp_dir().join(format!("peak-project-{name}-{}", process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    Self(fs::canonicalize(path).unwrap())
  }

  pub(crate) fn path(&self, inside: &str) -> PathBuf {
    self.0.join(inside)
  }

  pub(crate) fn write(&self, file: &str, text: &str) {
    let path = self.path(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
  }
}

impl Drop for Folder {
  fn drop(&mut self) {
    let _ = fs::remove_dir_all(&self.0);
  }
}
