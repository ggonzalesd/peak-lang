#include "help.h"
#include <stdio.h>
#include <string.h>

static const struct {
  const char *name, *text;
} topics[] = {
  { "run",
    "Run a program from source or bytecode.\n\n"
    "Usage: cauce <file>\n"
    "       cauce run [member]\n\n"
    "'cauce run' starts the src/main.cau of the package of this folder, or of a\n"
    "member of its workspace.\n\n"
    "Examples:\n"
    "  cauce main.cau\n"
    "  cauce run\n"
    "  cauce run api\n" },
  { "init",
    "Create a package: a cauce.toml and its first file. It never changes a file.\n\n"
    "Usage: cauce init [--lib] [folder]\n\n"
    "Options:\n"
    "  --lib            Create src/lib.cau, for other packages to import\n\n"
    "Examples:\n"
    "  cauce init\n"
    "  cauce init shop\n" },
  { "add",
    "Add a dependency to the cauce.toml of this folder and download it.\n\n"
    "Usage: cauce add <source> [--as <name>]\n\n"
    "Without a version it uses the latest one.\n\n"
    "Examples:\n"
    "  cauce add github:ana/router\n"
    "  cauce add github:ana/router@3.4.0 --as old_router\n"
    "  cauce add workspace:users\n"
    "  cauce add path:../prices\n" },
  { "install",
    "Download the packages of the project and check them with cauce.lock.\n\n"
    "Usage: cauce install [--ci]\n\n"
    "Options:\n"
    "  --ci             Fail if cauce.lock does not match cauce.toml\n" },
  { "update",
    "Change the packages from GitHub to their latest version.\n\n"
    "Usage: cauce update [name]\n" },
  { "vendor",
    "Copy the packages to vendor, to use the project without the cache.\n\n"
    "Usage: cauce vendor\n" },
  { "build",
    "Compile a program to bytecode.\n\n"
    "Usage: cauce <file.cau> -o <output.cb>\n\n"
    "Example:\n"
    "  cauce main.cau -o main.cb\n"
    "  cauce main.cb\n" },
  { "check",
    "Look for errors without running the program. Also checks its tests.\n\n"
    "Usage: cauce check <file>\n" },
  { "fmt",
    "Print the formatted source. The file does not change.\n\n"
    "Usage: cauce fmt [--check] <file.cau>\n\n"
    "Options:\n"
    "  --check          Print nothing and fail if the file needs formatting\n" },
  { "test",
    "Run the tests of files and folders, or of the current folder.\n\n"
    "Usage: cauce test [options] [path...]\n\n"
    "Options:\n"
    "  --filter <text>  Run only the tests with this text in their name\n"
    "  --timeout <ms>   Stop a test that takes longer, 5000 by default and 0 for no limit\n"
    "  --ci             Fail if a test has .only\n\n"
    "Examples:\n"
    "  cauce test\n"
    "  cauce test tests/cart.test.cau\n"
    "  cauce test --filter \"Cart adds\"\n" },
};

enum { TOPICS = sizeof topics / sizeof *topics };

int is_command(const char *name) {
  const char *const names[] = { "init", "run", "add", "install", "update", "vendor", "check", "fmt", "test" };
  for (size_t i = 0; i < sizeof names / sizeof *names; i++)
    if (!strcmp(name, names[i])) return 1;
  return 0;
}

int print_help(const char *topic) {
  for (size_t i = 0; topic && i < TOPICS; i++) {
    if (strcmp(topics[i].name, topic)) continue;
    fputs(topics[i].text, stdout);
    return 1;
  }
  if (topic) return 0;
  fputs("Cauce, a small typed scripting language.\n\n"
        "Usage:\n"
        "  cauce <file>                   Run a program (.cau or .cb)\n"
        "  cauce <file.cau> -o <file.cb>  Compile it to bytecode\n"
        "  cauce init [folder]            Create a package\n"
        "  cauce run [member]             Run a package, or a member of the workspace\n"
        "  cauce add <source>             Add a dependency, such as github:ana/router\n"
        "  cauce install                  Download the packages of cauce.lock\n"
        "  cauce update [name]            Change packages to their latest version\n"
        "  cauce vendor                   Copy the packages to vendor\n"
        "  cauce check <file>             Look for errors without running it\n"
        "  cauce fmt [--check] <file>     Print the formatted source\n"
        "  cauce test [path...]           Run the tests\n"
        "  cauce help [topic]             Show this help, or more about a command\n\n"
        "Exit status: 0 on success, 1 if something failed and 2 if the command is not valid.\n", stdout);
  return 1;
}
