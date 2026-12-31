#include "help.h"
#include <stdio.h>
#include <string.h>

static const struct {
  const char *name, *text;
} topics[] = {
  { "run",
    "Run a program from source or bytecode.\n\n"
    "Usage: peak <file>\n"
    "       peak run [member]\n\n"
    "'peak run' starts the src/main.peak of the package of this folder, or of a\n"
    "member of its workspace.\n\n"
    "Examples:\n"
    "  peak main.peak\n"
    "  peak run\n"
    "  peak run api\n" },
  { "init",
    "Create a package: a peak.toml and its first file. It never changes a file.\n\n"
    "Usage: peak init [--lib] [folder]\n\n"
    "Options:\n"
    "  --lib            Create src/lib.peak, for other packages to import\n\n"
    "Examples:\n"
    "  peak init\n"
    "  peak init shop\n" },
  { "add",
    "Add a dependency to the peak.toml of this folder and download it.\n\n"
    "Usage: peak add <source> [--as <name>]\n\n"
    "Without a version it uses the latest one.\n\n"
    "Examples:\n"
    "  peak add github:ana/router\n"
    "  peak add github:ana/router@3.4.0 --as old_router\n"
    "  peak add workspace:users\n"
    "  peak add path:../prices\n" },
  { "install",
    "Download the packages of the project and check them with peak.lock.\n\n"
    "Usage: peak install [--ci]\n\n"
    "Options:\n"
    "  --ci             Fail if peak.lock does not match peak.toml\n" },
  { "update",
    "Change the packages from GitHub to their latest version.\n\n"
    "Usage: peak update [name]\n" },
  { "vendor",
    "Copy the packages to vendor, to use the project without the cache.\n\n"
    "Usage: peak vendor\n" },
  { "build",
    "Compile a program to bytecode.\n\n"
    "Usage: peak <file.peak> -o <output.peakc>\n\n"
    "Example:\n"
    "  peak main.peak -o main.peakc\n"
    "  peak main.peakc\n" },
  { "check",
    "Look for errors without running the program. Also checks its tests.\n\n"
    "Usage: peak check <file>\n" },
  { "fmt",
    "Print the formatted source. The file does not change.\n\n"
    "Usage: peak fmt [--check] <file.peak>\n\n"
    "Options:\n"
    "  --check          Print nothing and fail if the file needs formatting\n" },
  { "test",
    "Run the tests of files and folders, or of the current folder.\n\n"
    "Usage: peak test [options] [path...]\n\n"
    "Options:\n"
    "  --filter <text>  Run only the tests with this text in their name\n"
    "  --timeout <ms>   Stop a test that takes longer, 5000 by default and 0 for no limit\n"
    "  --ci             Fail if a test has .only\n\n"
    "Examples:\n"
    "  peak test\n"
    "  peak test tests/cart.test.peak\n"
    "  peak test --filter \"Cart adds\"\n" },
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
  fputs("Peak, a small typed scripting language.\n\n"
        "Usage:\n"
        "  peak <file>                      Run a program (.peak or .peakc)\n"
        "  peak <file.peak> -o <file.peakc> Compile it to bytecode\n"
        "  peak init [folder]               Create a package\n"
        "  peak run [member]                Run a package, or a member of the workspace\n"
        "  peak add <source>                Add a dependency, such as github:ana/router\n"
        "  peak install                     Download the packages of peak.lock\n"
        "  peak update [name]               Change packages to their latest version\n"
        "  peak vendor                      Copy the packages to vendor\n"
        "  peak check <file>                Look for errors without running it\n"
        "  peak fmt [--check] <file>        Print the formatted source\n"
        "  peak test [path...]              Run the tests\n"
        "  peak help [topic]                Show this help, or more about a command\n\n"
        "Exit status: 0 on success, 1 if something failed and 2 if the command is not valid.\n", stdout);
  return 1;
}
