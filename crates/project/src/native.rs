//! The libraries of C that a package names in its peak.toml.

use std::path::Path;

use peak_source::{Result, is_library_file};

use crate::Project;
use crate::manifest::{Manifest, Value};
use crate::paths;
use crate::report::{cut, plain};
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
  pub(crate) fn library(&mut self, importer: &Path, name: &str) -> Result<String> {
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
    let table = [b"native.", name.as_bytes()].concat();
    match manifest.find_text(&table, b"system") {
      Some(file) => Ok(String::from_utf8_lossy(&file.text).into_owned()),
      None => {
        let (name, file) = (cut(name, 60), cut(&manifest.path, 80));
        Err(fail(format!(
          "'{name}' is not in {file}. Write [native.{name}] with system = \"lib{name}.so.0\""
        )))
      }
    }
  }
}
