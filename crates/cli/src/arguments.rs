//! Reads the arguments into a command.

#[cfg(test)]
mod tests;

use std::ffi::{OsStr, OsString};

use crate::commands::problems::Shown;
use crate::{bytes, help};

/// A command that is valid. Paths and names are as the user wrote them.
#[derive(Debug, PartialEq, Eq)]
pub enum Command<'a> {
  /// The help of a topic, or the general one.
  Help(Option<&'a str>),
  Test(TestOptions<'a>),
  Init {
    library: bool,
    folder: &'a OsStr,
  },
  Install {
    frozen: bool,
  },
  Add {
    source: &'a OsStr,
    name: Option<&'a OsStr>,
  },
  Update {
    name: Option<&'a OsStr>,
  },
  Vendor,
  /// The language server, over the standard input and output.
  Lsp,
  /// `peak run`: the program of the package.
  RunPackage {
    member: Option<&'a OsStr>,
    arguments: &'a [OsString],
  },
  Run {
    path: &'a OsStr,
    arguments: &'a [OsString],
  },
  /// `peak -e` has the code, and `peak -` reads it from the standard input.
  Evaluate {
    code: Option<&'a OsStr>,
    arguments: &'a [OsString],
  },
  Check {
    path: &'a OsStr,
    shown: Shown,
  },
  /// Only to bytecode.
  Compile {
    source: &'a OsStr,
    output: &'a OsStr,
  },
  /// `peak build`: an executable for each program.
  Build {
    what: BuildSource<'a>,
    output: Option<&'a OsStr>,
  },
  Format {
    path: &'a OsStr,
    check: bool,
  },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildSource<'a> {
  File(&'a OsStr),
  /// A member of the workspace, or what the current folder has.
  Package(Option<&'a OsStr>),
}

#[derive(Debug, PartialEq, Eq)]
pub struct TestOptions<'a> {
  pub paths: Vec<&'a OsStr>,
  pub filter: Option<&'a OsStr>,
  /// In milliseconds, or zero without a limit.
  pub timeout: u32,
  pub ci: bool,
}

/// A wrong command. The help to suggest is the one of `command`.
#[derive(Debug, PartialEq, Eq)]
pub struct UsageError {
  pub command: Option<&'static str>,
  pub message: &'static str,
}

const TIMEOUT: u32 = 5000;

fn usage<T>(command: Option<&'static str>, message: &'static str) -> Result<T, UsageError> {
  Err(UsageError { command, message })
}

fn is_help(argument: &OsString) -> bool {
  argument == "--help" || argument == "-h"
}

fn is_option(argument: &OsString) -> bool {
  bytes(argument).starts_with(b"-")
}

pub fn parse(arguments: &[OsString]) -> Result<Command<'_>, UsageError> {
  let Some((first, rest)) = arguments.split_first() else { return Ok(Command::Help(None)) };
  if is_help(first) {
    return Ok(Command::Help(None));
  }
  if first == "help" {
    return help_command(rest);
  }
  match help::command(first) {
    Some(command) => match rest {
      [only] if is_help(only) => Ok(Command::Help(Some(command))),
      _ => named(command, rest),
    },
    None => unnamed(first, rest),
  }
}

fn help_command(rest: &[OsString]) -> Result<Command<'_>, UsageError> {
  match rest {
    [] => Ok(Command::Help(None)),
    [topic] => match topic.to_str().filter(|topic| help::text(topic).is_some()) {
      Some(topic) => Ok(Command::Help(Some(topic))),
      None => usage(None, "Unknown help topic"),
    },
    _ => usage(None, "Expected one topic"),
  }
}

/// A file to run, or to compile with `-o`.
fn unnamed<'a>(first: &'a OsString, rest: &'a [OsString]) -> Result<Command<'a>, UsageError> {
  if first == "-" {
    return Ok(Command::Evaluate { code: None, arguments: after_dashes(rest) });
  }
  if first == "-e" {
    let Some((code, rest)) = rest.split_first() else {
      return usage(None, "Expected the code after '-e'");
    };
    return Ok(Command::Evaluate { code: Some(code), arguments: after_dashes(rest) });
  }
  if is_option(first) {
    return usage(None, "Unknown option");
  }
  match rest {
    [option, output] if option == "-o" => Ok(Command::Compile { source: first, output }),
    [option, ..] if option == "-o" => {
      usage(None, "Expected one file after '-o'. Write '--' before the arguments of the program")
    }
    // With `--`, a program can get a `-o` too.
    _ => Ok(Command::Run { path: first, arguments: after_dashes(rest) }),
  }
}

fn after_dashes(rest: &[OsString]) -> &[OsString] {
  match rest {
    [option, arguments @ ..] if option == "--" => arguments,
    arguments => arguments,
  }
}

fn named<'a>(command: &'static str, rest: &'a [OsString]) -> Result<Command<'a>, UsageError> {
  let fail = |message| usage(Some(command), message);
  let option = rest.first().is_some_and(is_option);
  if command == "run" {
    return run_package(rest);
  }
  match (command, rest) {
    ("test", _) => match test_options(rest) {
      Some(options) => Ok(Command::Test(options)),
      None => fail("Unknown option or wrong value"),
    },
    ("init", _) => init(rest),
    ("install", []) => Ok(Command::Install { frozen: false }),
    ("install", [flag]) if flag == "--ci" => Ok(Command::Install { frozen: true }),
    ("install", _) => fail("Unknown option"),
    ("add", [source]) if !option => Ok(Command::Add { source, name: None }),
    ("add", [source, flag, name]) if !option && flag == "--as" => {
      Ok(Command::Add { source, name: Some(name) })
    }
    ("add", _) => fail("Expected one package"),
    ("update", []) => Ok(Command::Update { name: None }),
    ("update", [name]) if !option => Ok(Command::Update { name: Some(name) }),
    ("update", _) => fail("Expected the name of a dependency"),
    ("vendor", []) => Ok(Command::Vendor),
    ("vendor", _) => fail("Too many arguments"),
    // Many editors add the option.
    ("lsp", []) => Ok(Command::Lsp),
    ("lsp", [flag]) if flag == "--stdio" => Ok(Command::Lsp),
    ("lsp", _) => fail("Too many arguments"),
    ("build", _) => build(rest),
    ("check", _) => check(rest),
    ("fmt", [flag]) if flag == "--check" => Ok(Command::Format { path: OsStr::new("."), check: true }),
    ("fmt", [flag, path]) if flag == "--check" => Ok(Command::Format { path, check: true }),
    ("fmt", [path]) => Ok(Command::Format { path, check: false }),
    _ => fail("Expected one file or folder"),
  }
}

/// The name of a package has no dot, and only the official ones have a slash.
fn is_file(name: &OsString) -> bool {
  let path = bytes(name);
  path.iter().any(|c| matches!(c, b'/' | b'.')) && !path.starts_with(b"extra/")
}

fn build(rest: &[OsString]) -> Result<Command<'_>, UsageError> {
  let (names, output) = match rest {
    [names @ .., option, output] if option == "-o" => (names, Some(output.as_os_str())),
    _ => (rest, None),
  };
  let what = match names {
    [] => BuildSource::Package(None),
    [name] if is_option(name) => return usage(Some("build"), "Unknown option"),
    [name] if is_file(name) => BuildSource::File(name),
    [name] => BuildSource::Package(Some(name)),
    _ => return usage(Some("build"), "Expected one package or file, and one file after '-o'"),
  };
  Ok(Command::Build { what, output })
}

/// A member, and after `--` the arguments of the program.
fn run_package(rest: &[OsString]) -> Result<Command<'_>, UsageError> {
  let fail = |message| usage(Some("run"), message);
  let (names, arguments) = match rest.iter().position(|argument| argument == "--") {
    Some(at) => (rest.get(..at).unwrap_or_default(), rest.get(at + 1..).unwrap_or_default()),
    None => (rest, [].as_slice()),
  };
  match names {
    [] => Ok(Command::RunPackage { member: None, arguments }),
    [member] if !is_option(member) => {
      if is_file(member) {
        return fail("Expected the name of a package. Run a file without 'run'");
      }
      Ok(Command::RunPackage { member: Some(member), arguments })
    }
    [member, _, ..] if !is_option(member) => fail("Write '--' before the arguments of the program"),
    _ => fail("Expected the name of a package"),
  }
}

fn init(rest: &[OsString]) -> Result<Command<'_>, UsageError> {
  let (mut library, mut folder) = (false, None);
  for argument in rest {
    if argument == "--lib" {
      library = true;
    } else if folder.is_some() || is_option(argument) || argument.is_empty() {
      return usage(Some("init"), "Expected one folder");
    } else {
      folder = Some(argument.as_os_str());
    }
  }
  Ok(Command::Init { library, folder: folder.unwrap_or(OsStr::new(".")) })
}

fn check(rest: &[OsString]) -> Result<Command<'_>, UsageError> {
  let fail = |message| usage(Some("check"), message);
  let (mut path, mut shown) = (None, Shown::default());
  let mut arguments = rest.iter();
  while let Some(argument) = arguments.next() {
    if argument == "--format" {
      shown.json = match arguments.next().and_then(|value| value.to_str()) {
        Some("json") => true,
        Some("text") => false,
        _ => return fail("Expected 'text' or 'json' after '--format'"),
      };
    } else if argument == "--max-errors" {
      let Some(most) = arguments.next().and_then(whole_number).filter(|most| *most > 0) else {
        return fail("Expected a number from 1 after '--max-errors'");
      };
      shown.max_errors = usize::try_from(most).ok();
    } else if argument == "--deny-warnings" {
      shown.deny_warnings = true;
    } else if is_option(argument) {
      return fail("Unknown option");
    } else if path.is_some() {
      return fail("Expected one file or folder");
    } else {
      path = Some(argument.as_os_str());
    }
  }
  Ok(Command::Check { path: path.unwrap_or(OsStr::new(".")), shown })
}

/// Nothing after an unknown option or a wrong value.
fn test_options(rest: &[OsString]) -> Option<TestOptions<'_>> {
  let mut options = TestOptions { paths: Vec::new(), filter: None, timeout: TIMEOUT, ci: false };
  let mut arguments = rest.iter();
  while let Some(argument) = arguments.next() {
    if argument == "--ci" {
      options.ci = true;
    } else if argument == "--filter" {
      options.filter = Some(arguments.next()?);
    } else if argument == "--timeout" {
      options.timeout = whole_number(arguments.next()?)?;
    } else if is_option(argument) {
      return None;
    } else {
      options.paths.push(argument);
    }
  }
  Some(options)
}

/// Only digits, up to the largest i32.
fn whole_number(value: &OsString) -> Option<u32> {
  let value = value.to_str()?;
  if !value.bytes().all(|c| c.is_ascii_digit()) {
    return None;
  }
  value.parse::<i32>().ok().and_then(|value| u32::try_from(value).ok())
}
