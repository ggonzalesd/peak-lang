//! `peak build`: one executable that has the runner and a program.

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::Path;

use peak_bytecode::program::Program;
use peak_bytecode::verify::Verified;
use peak_project::{Files, Project};
use peak_runner::bundle;

use super::{Action, on_file, report, usage};
use crate::Status;
use crate::arguments::{BuildSource, UsageError};
use crate::diagnostics::{Stream, report_compile};

/// They are next to `peak`. Only the second one can encrypt.
const RUNNER: &str = "peak-runner";
const RUNNER_TLS: &str = "peak-runner-tls";
/// What `std/tls` asks the host for.
const TLS: [&[u8]; 2] = [b"net.start_tls", b"net.authority"];

fn runner_of(program: &Program) -> &'static str {
  let has = |name: &[u8]| program.code.windows(name.len()).any(|bytes| bytes == name);
  let encrypts = TLS.into_iter().any(has);
  if encrypts { RUNNER_TLS } else { RUNNER }
}

pub(super) struct Executable<'a> {
  name: &'a str,
  version: Option<&'a str>,
  output: &'a Path,
}

pub(super) fn build(what: BuildSource<'_>, output: Option<&OsStr>) -> Status {
  if output.is_some_and(is_source) {
    let message = "That is the name of a file of Peak. For bytecode, write 'peak main.peak -o main.peakc'";
    return usage(&UsageError { command: Some("build"), message });
  }
  let member = match what {
    BuildSource::File(file) => return build_file(file, output),
    BuildSource::Package(member) => member.map(OsStr::to_string_lossy),
  };
  let programs = match Project::new().find_programs(member.as_deref()) {
    Ok(programs) => programs,
    Err(error) => {
      report_compile(Stream::Errors, &error);
      return Status::Failure;
    }
  };
  if output.is_some() && programs.len() > 1 {
    let message = "The workspace has several programs. Write the name of one with '-o'";
    return usage(&UsageError { command: Some("build"), message });
  }
  let mut status = Status::Success;
  for program in &programs {
    let output = output.map_or(program.output.as_path(), Path::new);
    let executable = Executable { name: &program.name, version: program.version.as_deref(), output };
    let files = Some(Files::new(Project::new()));
    if on_file(program.source.as_os_str(), files, Action::Build(&executable)) != Status::Success {
      status = Status::Failure;
    }
  }
  status
}

fn is_source(path: &OsStr) -> bool {
  Path::new(path).extension().is_some_and(|extension| extension == "peak" || extension == "peakc")
}

/// A file without a package makes an executable with its name in this folder.
fn build_file(file: &OsStr, output: Option<&OsStr>) -> Status {
  let stem = Path::new(file).file_stem().unwrap_or(file);
  let name = stem.to_string_lossy();
  let output = Path::new(output.unwrap_or(stem));
  on_file(file, None, Action::Build(&Executable { name: &name, version: None, output }))
}

impl Executable<'_> {
  pub(super) fn write(&self, program: &Verified) -> Status {
    let shown = self.output.to_string_lossy();
    let name = runner_of(program.program());
    let runner = env::current_exe().map(|peak| peak.with_file_name(name)).and_then(fs::read);
    let Ok(runner) = runner else {
      return report("peak", "build", &format!("Cannot read {name}, which has to be next to peak"));
    };
    // Without a folder it is of the system, and each computer has its own.
    let mut libraries = Vec::new();
    for name in program.libraries().into_iter().filter(|name| name.contains('/')) {
      match fs::read(name) {
        Ok(bytes) => libraries.push((name.to_owned(), bytes)),
        Err(error) => return report(name, "build", &format!("Cannot read it: {error}")),
      }
    }
    match self.save(&runner, &program.program().save(), &libraries) {
      Ok(size) => {
        // Tenths of a megabyte.
        let tenths = size / 100_000;
        let line = format!("Built {shown} ({}.{} MB)\n", tenths / 10, tenths % 10);
        Stream::Output.write(line.as_bytes());
        Status::Success
      }
      Err(error) => report(&shown, "build", &format!("Cannot write it: {error}")),
    }
  }

  /// The old executable can be running, and it stays whole if this one fails.
  fn save(&self, runner: &[u8], program: &[u8], libraries: &[(String, Vec<u8>)]) -> io::Result<u64> {
    if let Some(folder) = self.output.parent() {
      fs::create_dir_all(folder)?;
    }
    let mut new = OsString::from(self.output);
    new.push(".new");
    let result = self.fill(Path::new(&new), runner, program, libraries).and_then(|()| {
      fs::rename(&new, self.output)?;
      Ok(fs::metadata(self.output)?.len())
    });
    if result.is_err() {
      let _ = fs::remove_file(&new);
    }
    result
  }

  fn fill(
    &self,
    path: &Path,
    runner: &[u8],
    program: &[u8],
    libraries: &[(String, Vec<u8>)],
  ) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o777);
    let mut file = BufWriter::new(options.open(path)?);
    bundle::write(&mut file, runner, program, libraries, self.name, self.version)?;
    file.flush()
  }
}
