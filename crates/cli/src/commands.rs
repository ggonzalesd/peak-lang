//! What each command does.

pub mod problems;
mod tree;

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;

use peak_bytecode::program::Program;
use peak_bytecode::verify::Verified;
use peak_project::{Files, Project, create_package};
use peak_source::{Diagnostic, Source};
use peak_sys::signal;
use peak_vm::End;

use crate::arguments::{Command, UsageError, parse};
use crate::compile::{self, Failure, RootError};
use crate::console::Console;
use crate::diagnostics::{
  Runtime, Stream, print_error, remember_code, report_all, report_compile, report_runtime,
};
use crate::{Status, help, testing};

/// Runs `peak` with its arguments, without the name of the program.
pub fn run(arguments: &[OsString]) -> Status {
  match parse(arguments) {
    Ok(command) => execute(command),
    Err(error) => usage(&error),
  }
}

fn usage(error: &UsageError) -> Status {
  let space = if error.command.is_some() { " " } else { "" };
  let command = error.command.unwrap_or_default();
  print_error(format_args!("peak: {}. See 'peak help{space}{command}'", error.message));
  Status::Usage
}

fn execute(command: Command<'_>) -> Status {
  match command {
    Command::Help(topic) => {
      let text = topic.and_then(help::text).unwrap_or(help::GENERAL);
      Stream::Output.write(text.as_bytes());
      Status::Success
    }
    Command::Test(options) => testing::test(&options),
    Command::Init { library, folder } => init(folder, library),
    Command::Install { frozen } => package(|project, out| project.install(frozen, out)),
    Command::Add { source, name } => {
      let (source, name) = (source.to_string_lossy(), name.map(OsStr::to_string_lossy));
      package(|project, out| project.add(&source, name.as_deref(), out))
    }
    Command::Update { name } => {
      let name = name.map(OsStr::to_string_lossy);
      package(|project, out| project.update(name.as_deref(), out))
    }
    Command::Vendor => package(|project, out| project.vendor(out)),
    Command::Lsp => match peak_lsp::serve(&mut io::stdin().lock(), io::stdout()) {
      true => Status::Success,
      false => Status::Failure,
    },
    Command::RunPackage { member, arguments } => run_package(member, arguments),
    Command::Run { path, arguments } => on_file(path, None, Action::Run(arguments)),
    Command::Evaluate { code, arguments } => evaluate(code, arguments),
    Command::Check { path, shown } => tree::check(path, shown),
    Command::Build { source, output } => on_file(source, None, Action::Build(output)),
    Command::Format { path, check: true } if is_folder(path) => tree::check_format(path),
    Command::Format { path, check: false } if is_folder(path) => {
      usage(&UsageError { command: Some("fmt"), message: "A folder needs '--check'" })
    }
    Command::Format { path, check } => on_file(path, None, Action::Format { check }),
  }
}

fn is_folder(path: &OsStr) -> bool {
  Path::new(path).is_dir()
}

fn report(path: &str, phase: &str, message: &str) -> Status {
  print_error(format_args!("{path}: {phase}: {message}"));
  Status::Failure
}

fn init(folder: &OsStr, library: bool) -> Status {
  let shown = folder.to_string_lossy();
  if let Err(message) = create_package(Path::new(folder), library) {
    return report(&shown, "init", message);
  }
  let mut line = b"Created ".to_vec();
  if folder != "." {
    line.extend_from_slice(folder.as_encoded_bytes());
    if !line.ends_with(b"/") {
      line.push(b'/');
    }
  }
  line.extend_from_slice(b"peak.toml\n");
  Stream::Output.write(&line);
  Status::Success
}

fn package(work: impl FnOnce(&mut Project, &mut dyn Write) -> Result<(), Box<Diagnostic>>) -> Status {
  let mut out = io::stdout();
  let result = work(&mut Project::new(), &mut out);
  // The packages that it could download go before the error.
  let _ = out.flush();
  match result {
    Ok(()) => Status::Success,
    Err(error) => {
      report_compile(Stream::Errors, &error);
      Status::Failure
    }
  }
}

fn run_package(member: Option<&OsStr>, arguments: &[OsString]) -> Status {
  let mut files = Files::new(Project::new());
  let member = member.map(OsStr::to_string_lossy);
  match files.project.find_program(member.as_deref()) {
    Ok(path) => on_file(path.as_os_str(), Some(files), Action::Run(arguments)),
    Err(error) => {
      report_compile(Stream::Errors, &error);
      Status::Failure
    }
  }
}

#[derive(Clone, Copy)]
enum Action<'a> {
  /// With the arguments of the program.
  Run(&'a [OsString]),
  Build(&'a OsStr),
  Format {
    check: bool,
  },
}

fn on_file(argument: &OsStr, files: Option<Files>, action: Action<'_>) -> Status {
  let package = files.is_some();
  let mut files = files.unwrap_or_else(|| Files::new(Project::new()));
  let path = argument.to_string_lossy();
  let binary = argument.as_encoded_bytes().ends_with(b".peakc");
  if binary && matches!(action, Action::Build(_) | Action::Format { .. }) {
    return report(&path, "CLI", "Expected source code");
  }
  // A name that is not UTF-8 cannot be opened.
  let opened = match argument.to_str() {
    Some(path) => files.open_root(path).map_err(RootError::from),
    None => Err(RootError::Missing),
  };
  match opened {
    Err(RootError::Missing) => {
      let word = !path.contains(['.', '/']);
      if matches!(action, Action::Run(_)) && !package && word {
        return usage(&UsageError { command: None, message: "Unknown command" });
      }
      report(&path, "I/O", "Cannot open input file")
    }
    Err(RootError::Unreadable) if binary => report(&path, "bytecode", "Invalid bytecode header"),
    Err(RootError::Unreadable) => failed(&path, &Failure::Source(vec![*compile::read_error(&path)])),
    Err(RootError::Explained(error)) => failed(&path, &Failure::Source(vec![*error])),
    Ok(source) if binary => match Program::load(&source.text) {
      Ok(program) => match compile::accept(program) {
        Ok(program) => process(&path, &program, action, false),
        Err(failure) => failed(&path, &failure),
      },
      Err(message) => report(&path, "bytecode", message),
    },
    Ok(source) => match action {
      Action::Format { check } => format(source, &mut files, check),
      _ => on_source(source, &mut files, action),
    },
  }
}

fn on_source(source: Source, files: &mut Files, action: Action<'_>) -> Status {
  let path = source.path.clone();
  match compile::compile(source, files) {
    Ok(program) => process(&path, &program, action, true),
    Err(failure) => failed(&path, &failure),
  }
}

/// Code without a file. Its imports start at the current folder.
fn evaluate(code: Option<&OsStr>, arguments: &[OsString]) -> Status {
  let (path, text) = match code {
    Some(code) => ("[eval]", code.as_encoded_bytes().to_vec()),
    None => {
      let mut text = Vec::new();
      if io::stdin().read_to_end(&mut text).is_err() {
        return report("[stdin]", "I/O", "Read error");
      }
      ("[stdin]", text)
    }
  };
  remember_code(path, &text);
  let mut files = Files::new(Project::new());
  files.project.start(Path::new(path));
  let source =
    Source { path: path.to_owned(), identity: path.to_owned(), text, tests: false, open_end: true };
  on_source(source, &mut files, Action::Run(arguments))
}

fn failed(path: &str, failure: &Failure) -> Status {
  match failure {
    Failure::Source(errors) => report_all(Stream::Errors, errors),
    Failure::Bytecode(error) => {
      print_error(format_args!("{path}: verify (byte {}): {}", error.offset, error.message));
    }
  }
  Status::Failure
}

fn process(path: &str, program: &Verified, action: Action<'_>, from_source: bool) -> Status {
  match action {
    Action::Format { .. } => Status::Success,
    Action::Build(output) => save(output, program.program()),
    Action::Run(arguments) => {
      let Some(arguments) = arguments.iter().map(|argument| argument.to_str().map(str::to_owned)).collect()
      else {
        return report(path, "CLI", "The arguments must be UTF-8");
      };
      let never = AtomicBool::new(false);
      match peak_vm::run_closing(program, &mut Console::new(&never), signal::listen, arguments) {
        Ok(End::Done(0)) => Status::Success,
        Ok(End::Done(status)) => Status::Program(status),
        Ok(End::Left) => {
          signal::end_interrupted();
          Status::Failure
        }
        Err(stop) => {
          let _ = io::stdout().flush();
          let error = Runtime {
            path,
            program: program.program(),
            trace: &stop.trace,
            message: &stop.message,
            from_source,
          };
          report_runtime(Stream::Errors, &error);
          Status::Failure
        }
      }
    }
  }
}

fn save(output: &OsStr, program: &Program) -> Status {
  let path = output.to_string_lossy();
  let Ok(mut file) = File::create(output) else {
    return report(&path, "I/O", "Cannot open output file");
  };
  match file.write_all(&program.save()) {
    Ok(()) => Status::Success,
    Err(_) => report(&path, "I/O", "Write error"),
  }
}

fn format(source: Source, files: &mut Files, check: bool) -> Status {
  let path = source.path.clone();
  let formatted = match formatted(source, files) {
    Ok(Formatted { same: true, .. }) if check => return Status::Success,
    Ok(_) if check => return report(&path, "fmt", NOT_FORMATTED),
    Ok(formatted) => formatted.text,
    Err(Unformatted::Source(errors)) => {
      report_all(Stream::Errors, &errors);
      return Status::Failure;
    }
    Err(Unformatted::Other(message)) => return report(&path, "fmt", message),
  };
  let mut out = io::stdout();
  match out.write_all(formatted.as_bytes()).and_then(|()| out.flush()) {
    Ok(()) => Status::Success,
    Err(_) => report(&path, "fmt", "Write error"),
  }
}

const NOT_FORMATTED: &str = "Formatting required";

struct Formatted {
  text: String,
  /// It already had this format.
  same: bool,
}

enum Unformatted {
  Source(Vec<Diagnostic>),
  Other(&'static str),
}

fn formatted(mut source: Source, files: &mut Files) -> Result<Formatted, Unformatted> {
  source.tests = true;
  let text = source.text.clone();
  compile::check_syntax(source, files).map_err(Unformatted::Source)?;
  let text = String::from_utf8(text).map_err(|_| Unformatted::Other("Read error"))?;
  let formatted = peak_format::format_script(&text).map_err(Unformatted::Other)?;
  Ok(Formatted { same: formatted == text, text: formatted })
}
