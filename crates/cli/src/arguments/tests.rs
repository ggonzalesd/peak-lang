use std::ffi::{OsStr, OsString};

use super::{Command, Shown, UsageError, parse};

fn owned(arguments: &str) -> Vec<OsString> {
  arguments.split_whitespace().map(OsString::from).collect()
}

fn check(arguments: &str, expected: Command<'_>) {
  assert_eq!(parse(&owned(arguments)), Ok(expected), "{arguments}");
}

fn wrong(arguments: &str, command: Option<&'static str>, message: &'static str) {
  assert_eq!(parse(&owned(arguments)), Err(UsageError { command, message }), "{arguments}");
}

fn os(text: &str) -> &OsStr {
  OsStr::new(text)
}

#[test]
fn help() {
  for arguments in ["", "help", "--help", "-h", "-h more words"] {
    check(arguments, Command::Help(None));
  }
  check("help build", Command::Help(Some("build")));
  check("fmt --help", Command::Help(Some("fmt")));
  check("test -h", Command::Help(Some("test")));
  wrong("help help", None, "Unknown help topic");
  wrong("help fmt fmt", None, "Expected one topic");
}

#[test]
fn build() {
  use super::BuildSource::{File, Package};
  let build = |what, output| Command::Build { what, output };
  check("build", build(Package(None), None));
  check("build api", build(Package(Some(os("api"))), None));
  check("build extra/router", build(Package(Some(os("extra/router"))), None));
  check("build a.peak -o b", build(File(os("a.peak")), Some(os("b"))));
  check("build -o b", build(Package(None), Some(os("b"))));
  wrong("build --x", Some("build"), "Unknown option");
  wrong("build a b", Some("build"), "Expected one package or file, and one file after '-o'");
  wrong("build a -o", Some("build"), "Expected one package or file, and one file after '-o'");
}

#[test]
fn files() {
  check("a.peak", Command::Run { path: os("a.peak"), arguments: &[] });
  check("a.peak -o a.peakc", Command::Compile { source: os("a.peak"), output: os("a.peakc") });
  check("check a", Command::Check { path: os("a"), shown: Shown::default() });
  let shown = Shown { json: true, max_errors: Some(5), deny_warnings: true };
  check("check --format json a --max-errors 5 --deny-warnings", Command::Check { path: os("a"), shown });
  check("-e a b -o", Command::Evaluate { code: Some(os("a")), arguments: &owned("b -o") });
  check("-e a -- -- b", Command::Evaluate { code: Some(os("a")), arguments: &owned("-- b") });
  check("- a", Command::Evaluate { code: None, arguments: &owned("a") });
  wrong("-e", None, "Expected the code after '-e'");
  wrong("-x", None, "Unknown option");
  for wrong_one in ["--format", "--format xml"] {
    let arguments = format!("check {wrong_one}");
    wrong(&arguments, Some("check"), "Expected 'text' or 'json' after '--format'");
  }
  wrong("check --max-errors 0", Some("check"), "Expected a number from 1 after '--max-errors'");
  wrong("check --x", Some("check"), "Unknown option");
  check("fmt a", Command::Format { path: os("a"), check: false });
  check("check", Command::Check { path: os("."), shown: Shown::default() });
  check("fmt --check", Command::Format { path: os("."), check: true });
  check("fmt --check a", Command::Format { path: os("a"), check: true });
  wrong("--x", None, "Unknown option");
  for (arguments, given) in [("a b -o", "b -o"), ("a -- -o b", "-o b"), ("a --help", "--help")] {
    check(arguments, Command::Run { path: os("a"), arguments: &owned(given) });
  }
  let output = "Expected one file after '-o'. Write '--' before the arguments of the program";
  wrong("a -o", None, output);
  wrong("a -o b c", None, output);
  wrong("check a b", Some("check"), "Expected one file or folder");
  wrong("check a x", Some("check"), "Expected one file or folder");
  wrong("fmt", Some("fmt"), "Expected one file or folder");
  wrong("fmt a --check", Some("fmt"), "Expected one file or folder");
}

#[test]
fn packages() {
  check("run", Command::RunPackage { member: None, arguments: &[] });
  check("run api", Command::RunPackage { member: Some(os("api")), arguments: &[] });
  check("run extra/a.peak", Command::RunPackage { member: Some(os("extra/a.peak")), arguments: &[] });
  let file = "Expected the name of a package. Run a file without 'run'";
  wrong("run a.peak", Some("run"), file);
  wrong("run a/b", Some("run"), file);
  wrong("run -x", Some("run"), "Expected the name of a package");
  check("run -- a", Command::RunPackage { member: None, arguments: &owned("a") });
  check("run api -- -x --", Command::RunPackage { member: Some(os("api")), arguments: &owned("-x --") });
  wrong("run a b", Some("run"), "Write '--' before the arguments of the program");
  check("init", Command::Init { library: false, folder: os(".") });
  check("init a --lib", Command::Init { library: true, folder: os("a") });
  wrong("init a b", Some("init"), "Expected one folder");
  wrong("init --x", Some("init"), "Expected one folder");
  check("install --ci", Command::Install { frozen: true });
  wrong("install --ci --ci", Some("install"), "Unknown option");
  check("add a --as -b", Command::Add { source: os("a"), name: Some(os("-b")) });
  wrong("add", Some("add"), "Expected one package");
  wrong("add -x", Some("add"), "Expected one package");
  wrong("add a --as", Some("add"), "Expected one package");
  wrong("update -x", Some("update"), "Expected the name of a dependency");
  wrong("vendor x", Some("vendor"), "Too many arguments");
}

#[test]
fn tests_and_their_options() {
  let arguments = owned("test a --filter -x --timeout 0 --ci b");
  let Ok(Command::Test(options)) = parse(&arguments) else { panic!("{arguments:?}") };
  assert_eq!(options.paths, [os("a"), os("b")]);
  assert_eq!((options.filter, options.timeout, options.ci), (Some(os("-x")), 0, true));
  let message = "Unknown option or wrong value";
  for wrong_one in ["--filter", "--timeout", "--timeout -1", "--timeout +1", "--timeout 2147483648", "-x"] {
    wrong(&std::format!("test {wrong_one}"), Some("test"), message);
  }
}
