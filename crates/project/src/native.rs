//! The libraries of C that a package names in its peak.toml.

use std::path::Path;

use peak_source::{is_library_file, target};

use crate::Project;
use crate::manifest::{Manifest, Value};
use crate::paths;
use crate::report::{cut, name_of, plain};
use crate::resolve::shown_path;
use crate::workspace::package_folder;

fn allows(manifest: &Manifest, name: &str) -> bool {
  manifest.find(b"native", b"allow").is_some_and(|entry| match &entry.value {
    Value::List(names) => names.iter().any(|word| word.text == name.as_bytes()),
    Value::Text(_) => false,
  })
}

impl Project {
  /// The file of a library, from the name that a file writes. The package of
  /// the program decides which other ones can use C.
  pub(crate) fn library(&mut self, importer: &Path, name: &str) -> peak_source::Result<String> {
    let fail = |message: String| plain("", "C352", message);
    let Some(folder) = self.package_of(importer) else {
      if is_library_file(name) {
        return Ok(name.to_owned());
      }
      return Err(fail("Write the file of the library, as in extern \"libsqlite3.so.0\"".to_owned()));
    };
    let manifest = self.load_manifest(&folder)?;
    if let Some(program) = package_folder(self.program.clone())
      && !paths::same(&program, &folder)
    {
      let program = self.load_manifest(&program)?;
      let package = manifest.name.as_deref().unwrap_or_default();
      if !allows(&program, package) {
        let (package, file) = (cut(package, 60), cut(&program.path, 80));
        let message =
          format!("The package '{package}' uses a library of C. Add it to 'allow' in [native] of {file}");
        return Err(fail(message));
      }
    }
    if is_library_file(name) {
      return Ok(name.to_owned());
    }
    own_library(&manifest, name).map_err(fail)
  }
}

/// The library of the system, or the file of the package for this one.
fn own_library(manifest: &Manifest, name: &str) -> Result<String, String> {
  let table = [b"native.", name.as_bytes()].concat();
  let (shown, file) = (cut(name, 60), cut(&manifest.path, 80));
  if let Some(system) = manifest.find_text(&table, b"system") {
    return Ok(String::from_utf8_lossy(&system.text).into_owned());
  }
  let target = target();
  let Some(own) = manifest.find_text(&table, target.as_bytes()) else {
    return Err(match manifest.header(&table) {
      Some(_) => format!("[native.{shown}] of {file} has no library for {target}"),
      None => format!(
        "'{shown}' is not in {file}. Write [native.{shown}] with system = \"lib{shown}.so.0\", or with \
         {target} = \"native/lib{shown}.so\""
      ),
    });
  };
  let path = paths::join(&manifest.folder, &own.text);
  if !path.is_file() {
    return Err(format!("Cannot open '{}', which [native.{shown}] of {file} names", cut(&own.text, 100)));
  }
  // With a slash, the system does not look for it in its folders.
  let path = name_of(&shown_path(&path).map_err(|problem| problem.message)?);
  Ok(if path.contains('/') { path } else { format!("./{path}") })
}
