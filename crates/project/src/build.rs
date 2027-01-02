//! The programs that `peak build` makes, and where it puts them.

use std::path::PathBuf;
use std::rc::Rc;

use peak_source::Result;

use crate::Project;
use crate::manifest::Manifest;
use crate::paths;
use crate::report::{cut, plain};
use crate::resolve::{current_folder, shown_path};
use crate::workspace::package_folder;

#[derive(Debug, PartialEq, Eq)]
pub struct Program {
  pub name: String,
  pub version: Option<String>,
  /// Its src/main.peak, from the current folder.
  pub source: PathBuf,
  pub output: PathBuf,
}

impl Project {
  /// A member, the package of the current folder, or every program of a
  /// workspace without a [package].
  pub fn find_programs(&mut self, member: Option<&str>) -> Result<Vec<Program>> {
    if member.is_none()
      && let Some(folder) = package_folder(current_folder())
    {
      let root = self.load_manifest(&folder)?;
      if root.name.is_none()
        && let Some(workspace) = self.find_workspace(&root)?
      {
        let has_program = |item: &&Rc<Manifest>| paths::exists(&item.folder, "src/main.peak");
        let members: Vec<_> = workspace.members.iter().filter(has_program).collect();
        let programs = members.into_iter().map(|item| self.program(item)).collect::<Result<Vec<_>>>()?;
        if programs.is_empty() {
          return Err(plain(&root.path, "C333", "No member has a src/main.peak"));
        }
        return different_outputs(&root, programs);
      }
    }
    let manifest = self.program_manifest(member)?;
    Ok(vec![self.program(&manifest)?])
  }

  fn program(&mut self, manifest: &Rc<Manifest>) -> Result<Program> {
    let text = |table, key| manifest.find_text(table, key).map(|word| word.text.as_slice());
    let name = manifest.name.clone().unwrap_or_default();
    let output = match text(b"build", b"output") {
      Some(output) => paths::join(&manifest.folder, output),
      None => {
        // The name of an official package has a slash, as in extra/router.
        let file = name.rsplit('/').next().unwrap_or_default();
        paths::join(&self.lock_folder(manifest)?, format!("build/{file}").as_bytes())
      }
    };
    Ok(Program {
      version: text(b"package", b"version").map(|version| String::from_utf8_lossy(version).into_owned()),
      source: shown_path(&paths::join(&manifest.folder, b"src/main.peak"))?,
      output: paths::shown(&output),
      name,
    })
  }
}

fn different_outputs(root: &Manifest, programs: Vec<Program>) -> Result<Vec<Program>> {
  for (at, program) in programs.iter().enumerate() {
    if let Some(other) = programs.iter().take(at).find(|other| other.output == program.output) {
      let (first, second) = (cut(&other.name, 60), cut(&program.name, 60));
      let message = format!(
        "'{first}' and '{second}' have the same output. Write 'output' in the [build] of one of them"
      );
      return Err(plain(&root.path, "C333", message));
    }
  }
  Ok(programs)
}
