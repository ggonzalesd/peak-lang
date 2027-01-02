//! The texts of `peak help` and the names of the commands.

use std::ffi::OsStr;

const COMMANDS: [&str; 11] =
  ["init", "run", "build", "add", "install", "update", "vendor", "check", "fmt", "test", "lsp"];

pub(crate) fn command(name: &OsStr) -> Option<&'static str> {
  COMMANDS.into_iter().find(|command| name == *command)
}

pub(crate) const GENERAL: &str = "Peak, a small typed scripting language.

Usage:
  peak <file> [argument...]        Run a program (.peak or .peakc)
  peak <file.peak> -o <file.peakc> Compile it to bytecode
  peak -e <code> [argument...]     Run the code of the argument
  peak - [argument...]             Run the code of the standard input
  peak init [folder]               Create a package
  peak run [member]                Run a package, or a member of the workspace
  peak build [member]              Make an executable, which does not need peak
  peak add <source>                Add a dependency, such as github:ana/router
  peak install                     Download the packages of peak.lock
  peak update [name]               Change packages to their latest version
  peak vendor                      Copy the packages to vendor
  peak check [path]                Look for errors without running it
  peak fmt <file>                  Print the formatted source
  peak fmt --check [path]          Look for files that need formatting
  peak test [path...]              Run the tests
  peak lsp                         Start the server that editors use
  peak help [topic]                Show this help, or more about a command

Exit status: 0 on success, 1 if something failed and 2 if the command is not valid.
";

const TOPICS: [(&str, &str); 11] = [
  (
    "run",
    "Run a program from source or bytecode.

Usage: peak <file> [argument...]
       peak -e <code> [argument...]
       peak - [argument...]
       peak run [member] [-- argument...]

The program has its arguments in 'process.args', from std/process.

'peak run' starts the src/main.peak of the package of this folder, or of a
member of its workspace.

Examples:
  peak main.peak
  peak build.peak release --fast
  peak -e 'console.log(\"hi\")'
  peak run
  peak run api -- --port 80
",
  ),
  (
    "init",
    "Create a package: a peak.toml and its first file. It never changes a file.

Usage: peak init [--lib] [folder]

Options:
  --lib            Create src/lib.peak, for other packages to import

Examples:
  peak init
  peak init shop
",
  ),
  (
    "add",
    "Add a dependency to the peak.toml of this folder and download it.

Usage: peak add <source> [--as <name>]

Without a version it uses the latest one.

Examples:
  peak add github:ana/router
  peak add github:ana/router@3.4.0 --as old_router
  peak add workspace:users
  peak add path:../prices
",
  ),
  (
    "install",
    "Download the packages of the project and check them with peak.lock.

Usage: peak install [--ci]

Options:
  --ci             Fail if peak.lock does not match peak.toml
",
  ),
  (
    "update",
    "Change the packages from GitHub to their latest version.

Usage: peak update [name]
",
  ),
  (
    "vendor",
    "Copy the packages to vendor, to use the project without the cache.

Usage: peak vendor
",
  ),
  (
    "build",
    "Make an executable, which runs on a computer without peak.

Usage: peak build [member] [-o <output>]
       peak build <file.peak> [-o <output>]

It builds the src/main.peak of the package of this folder, or of a member of its
workspace. At the root of a workspace, it builds every program.

The executable goes to build/<name>, or to the 'output' of [build] in peak.toml.
The one of a file goes to this folder, with the name of the file.

For bytecode, which needs peak to run: peak <file.peak> -o <output.peakc>

Examples:
  peak build
  peak build api -o server
  peak build tools/clean.peak
  peak main.peak -o main.peakc
",
  ),
  (
    "check",
    "Look for errors without running anything. Without a path, checks the current folder.

Usage: peak check [options] [path]

  file.peak        Its syntax and types, with its imports and tests. Also warns
                   about what is deprecated
  file.peakc       That the bytecode is valid and safe to run
  folder           Every .peak file inside it, except hidden folders and vendor
  --format json    Write one JSON document to the standard output, for a program.
                   Each problem has severity, code, message and path, and if it
                   has a place, line, column, length and source
  --max-errors N   Show the first N errors. Without it, 20 as text, and all of
                   them as JSON
  --deny-warnings  Fail if there is a warning

It does not calculate values: 'let x = 1 / 0;' passes, and fails when it runs.

Exit status: 0 without errors, even with warnings, and 1 with errors.

Examples:
  peak check
  peak check --format json --max-errors 5 src
  peak check src/main.peak
  peak check main.peakc
",
  ),
  (
    "fmt",
    "Print the formatted source. The file does not change.

Usage: peak fmt <file.peak>
       peak fmt --check [path]

Options:
  --check          Name the files that need formatting, and fail if there is any.
                   Takes a file or a folder, by default the current one
",
  ),
  (
    "test",
    "Run the tests of files and folders, or of the current folder.

Usage: peak test [options] [path...]

Options:
  --filter <text>  Run only the tests with this text in their name
  --timeout <ms>   Stop a test that takes longer, 5000 by default and 0 for no limit
  --ci             Fail if a test has .only

Examples:
  peak test
  peak test tests/cart.test.peak
  peak test --filter \"Cart adds\"
",
  ),
  (
    "lsp",
    "Start the language server, which shows errors and formats in an editor.

Usage: peak lsp

The editor starts it and talks to it over the standard input and output.
",
  ),
];

/// The help of a topic, which is a command.
pub(crate) fn text(topic: &str) -> Option<&'static str> {
  TOPICS.into_iter().find(|(name, _)| *name == topic).map(|(_, text)| text)
}
