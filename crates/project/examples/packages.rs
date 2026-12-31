//! Runs the package commands of the CLI, to compare them with the C.

use std::env;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::ExitCode;

use peak_project::{Files, Project, create_package};
use peak_source::{Diagnostic, Loader, OpenError, Span};

/// The errors of an import are at its name, after `from `.
fn import_error(importer: &str, name: &str, code: &'static str, message: String) -> Box<Diagnostic> {
  let length = u32::try_from(name.len() + 2).unwrap_or(u32::MAX);
  let span = Span { line: 1, column: 6, offset: 5, length, file: 0 };
  Diagnostic::new(span, code, message).in_file(importer)
}

/// What the compiler does with a name, to show the same errors.
fn resolve(files: &mut Files, importer: &str, name: &str) -> Result<String, Box<Diagnostic>> {
  let fail = |code, message| Err(import_error(importer, name, code, message));
  let package =
    !name.starts_with("./") && !name.starts_with("../") && (!name.starts_with('@') || !name.contains('/'));
  let folder = !package && !name.ends_with(".peak");
  let slash = if name.ends_with('/') { "" } else { "/" };
  let target = if folder { format!("{name}{slash}index.peak") } else { name.to_owned() };
  let explain = |mut error: Box<Diagnostic>| {
    if error.path.is_empty() {
      error = import_error(importer, name, error.code, error.message);
    }
    error
  };
  let clip = |text: &str| peak_source::clip(text, 150).to_owned();
  match files.open(importer, &target) {
    Ok(source) => Ok(source.path),
    Err(OpenError::Explained(error)) => Err(explain(error)),
    Err(OpenError::Unreadable) => fail("C307", format!("Cannot read '{}'", clip(&target))),
    Err(OpenError::Missing) if package => {
      fail("C310", format!("Unknown module '{}'. The path of a file starts with ./ or ../", clip(name)))
    }
    Err(OpenError::Missing) if folder && !name.ends_with('/') => {
      match files.open(importer, &format!("{name}.peak")) {
        Ok(_) => fail("C307", format!("Write the extension of the file: \"{}.peak\"", clip(name))),
        Err(OpenError::Explained(error)) => Err(explain(error)),
        Err(_) => fail("C307", format!("Cannot open '{}'", clip(&format!("{name}/index.peak")))),
      }
    }
    Err(OpenError::Missing) => fail("C307", format!("Cannot open '{}'", clip(&target))),
  }
}

/// As report_compile of the C, without colors.
fn report(error: &Diagnostic) {
  let mut output = io::stderr().lock();
  let span = error.span;
  let _ = write!(output, "{}", error.path);
  if span.line > 0 {
    let _ = write!(output, ":{}:{}", span.line, span.column);
  }
  let _ = writeln!(output, ": error[{}]: {}", error.code, error.message);
  if span.line == 0 {
    return;
  }
  let Ok(mut source) = File::open(&error.path) else { return };
  let start = span.offset.saturating_sub(span.column.saturating_sub(1));
  if source.seek(SeekFrom::Start(start.into())).is_err() {
    return;
  }
  let mut line = Vec::new();
  if BufReader::new(source).read_until(b'\n', &mut line).is_err() {
    return;
  }
  let length = line.iter().position(|&c| c == b'\r' || c == b'\n' || c == 0).unwrap_or(line.len());
  let line = line.get(..length).unwrap_or_default();
  let number = format!("{} | ", span.line);
  let _ = output.write_all(number.as_bytes());
  let _ = output.write_all(line);
  let _ = write!(output, "\n{:width$} | ", "", width = number.len() - 3);
  let before = line.iter().take(span.column.saturating_sub(1) as usize);
  let marks: String = before.map(|&c| if c == b'\t' { '\t' } else { ' ' }).collect();
  let _ = writeln!(output, "{marks}^{}", "~".repeat(span.length.saturating_sub(1) as usize));
}

fn usage(command: &str, message: &str) -> ExitCode {
  eprintln!("peak: {message}. See 'peak help {command}'");
  ExitCode::from(2)
}

fn finish(result: Result<(), Box<Diagnostic>>) -> ExitCode {
  // The packages that it could download go before the error.
  let _ = io::stdout().flush();
  match result {
    Ok(()) => ExitCode::SUCCESS,
    Err(error) => {
      report(&error);
      ExitCode::FAILURE
    }
  }
}

fn init(arguments: &[&str]) -> ExitCode {
  let (mut library, mut folder) = (false, None);
  for &argument in arguments {
    if argument == "--lib" {
      library = true;
    } else if folder.is_some() || argument.starts_with('-') || argument.is_empty() {
      return usage("init", "Expected one folder");
    } else {
      folder = Some(argument);
    }
  }
  let folder = folder.unwrap_or(".");
  if let Err(message) = create_package(Path::new(folder), library) {
    eprintln!("{folder}: init: {message}");
    return ExitCode::FAILURE;
  }
  let bare = folder == ".";
  let slash = if bare || folder.ends_with('/') { "" } else { "/" };
  println!("Created {}{slash}peak.toml", if bare { "" } else { folder });
  ExitCode::SUCCESS
}

fn main() -> ExitCode {
  let arguments: Vec<String> = env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
  let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
  let Some((&command, rest)) = arguments.split_first() else { return usage("", "Expected a command") };
  let option = rest.first().is_some_and(|argument| argument.starts_with('-'));
  let mut project = Project::new();
  let out = &mut io::stdout();
  match (command, rest) {
    ("init", _) => init(rest),
    ("install", []) => finish(project.install(false, out)),
    ("install", ["--ci"]) => finish(project.install(true, out)),
    ("install", _) => usage(command, "Unknown option"),
    ("add", [source]) if !option => finish(project.add(source, None, out)),
    ("add", [source, "--as", name]) if !option => finish(project.add(source, Some(name), out)),
    ("add", _) => usage(command, "Expected one package"),
    ("update", []) => finish(project.update(None, out)),
    ("update", [name]) if !option => finish(project.update(Some(name), out)),
    ("update", _) => usage(command, "Expected the name of a dependency"),
    ("vendor", []) => finish(project.vendor(out)),
    ("vendor", _) => usage(command, "Too many arguments"),
    // For tests: what `run` would open and what an import finds.
    ("program", _) => match project.find_program(rest.first().copied()) {
      Ok(path) => {
        println!("{}", path.display());
        ExitCode::SUCCESS
      }
      Err(error) => finish(Err(error)),
    },
    // The first file of the program is the importer if there is no other.
    ("resolve", [importer, name, root @ ..]) => {
      let mut files = Files::new(project);
      if files.open_root(root.first().unwrap_or(importer)).is_err() {
        eprintln!("{importer}: I/O: Cannot open input file");
        return ExitCode::FAILURE;
      }
      match resolve(&mut files, importer, name) {
        Ok(path) => {
          println!("{path}");
          ExitCode::SUCCESS
        }
        Err(error) => finish(Err(error)),
      }
    }
    _ => usage(command, "Unknown command"),
  }
}
