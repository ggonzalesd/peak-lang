//! Creates a new package.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use crate::names::is_package_name;
use crate::paths;

const PROGRAM: &str = "from \"std/console\" import { console };\n\nconsole.log(\"Hello from Peak\")!;\n";
const LIBRARY: &str = "export fn greet(name: string) -> string {\n  return \"Hello, {name}\";\n}\n\n\
  test \"greet\" {\n  assert(greet(\"Ana\") == \"Hello, Ana\");\n}\n";

/// Never overwrites a file.
fn create_file(path: &Path, text: &str) -> bool {
  File::create_new(path).and_then(|mut file| file.write_all(text.as_bytes())).is_ok()
}

/// The name of the folder, with the characters that a package can have.
fn package_name(folder: &[u8]) -> String {
  let base = folder.rsplit(|&c| c == b'/').next().unwrap_or_default();
  let mut name = String::new();
  for c in base.iter().map(u8::to_ascii_lowercase) {
    if c.is_ascii_lowercase() || (!name.is_empty() && (c.is_ascii_digit() || c == b'_')) {
      name.push(char::from(c));
    } else if !name.is_empty() && !name.ends_with('-') {
      name.push('-');
    }
  }
  let name = name.trim_end_matches('-');
  if is_package_name(name.as_bytes()) { name.to_owned() } else { "app".to_owned() }
}

/// Creates peak.toml and its first file in a folder. Returns a message if it
/// fails.
pub fn create_package(folder: &Path, library: bool) -> Result<(), &'static str> {
  if !paths::create_folders(folder) {
    return Err("Cannot create the folder");
  }
  let real = paths::real_path(folder).ok_or("Cannot open the folder")?;
  if paths::exists(&real, "peak.toml") {
    return Err("There is already a peak.toml");
  }
  let name = package_name(paths::bytes(&real));
  let source = paths::join(&real, b"src");
  if fs::create_dir(&source).is_err_and(|error| error.kind() != io::ErrorKind::AlreadyExists) {
    return Err("Cannot create the folder src");
  }
  if !paths::exists(&source, "main.peak") && !paths::exists(&source, "lib.peak") {
    let (file, text): (&[u8], _) = if library { (b"lib.peak", LIBRARY) } else { (b"main.peak", PROGRAM) };
    if !create_file(&paths::join(&source, file), text) {
      return Err("Cannot write in src");
    }
  }
  let manifest = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n");
  if !create_file(&paths::join(&real, b"peak.toml"), &manifest) {
    return Err("Cannot write peak.toml");
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::package_name;

  #[test]
  fn names_of_folders() {
    assert_eq!(package_name(b"/a/2 My_App!"), "my_app");
    assert_eq!(package_name(b"/a/std"), "app");
    assert_eq!(package_name(b"/a/--x--y--"), "x-y");
    assert_eq!(package_name(b"/"), "app");
  }
}
