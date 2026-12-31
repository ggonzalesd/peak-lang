#include "diagnostics.h"
#include "files.h"
#include "runtime/vm.h"
#include "formatter/formatter.h"
#include "help.h"
#include "project/project.h"
#include "test.h"
#include <string.h>

enum { FAILURE = 1, USAGE = 2 };

static int report(const char *path, const char *phase, const char *message) {
  fprintf(stderr, "%s: %s: %s\n", path, phase, message);
  return FAILURE;
}

static int save(const char *path, const Program *program) {
  FILE *output = fopen(path, "wb");
  if (!output) return report(path, "I/O", "Cannot open output file");
  const char *error = save_bytecode(output, program);
  if (fclose(output)) error = "Write error";
  return error ? report(path, "I/O", error) : 0;
}

static int format(const char *path, FILE *input, int check) {
  if (fseek(input, 0, SEEK_SET)) return report(path, "I/O", "Cannot rewind source");
  FILE *output = check ? tmpfile() : stdout;
  if (!output) return report(path, "I/O", "Cannot open temporary file");
  const char *error = format_script(input, output);
  if (!error && fflush(output)) error = "Write error";
  if (check) {
    if (!error && (fseek(input, 0, SEEK_SET) || fseek(output, 0, SEEK_SET)))
      error = "Cannot compare formatted source";
    while (!error) {
      int original = fgetc(input);
      int formatted = fgetc(output);
      if (ferror(input) || ferror(output)) error = "Read error";
      else if (original != formatted) error = "Formatting required";
      if (original == EOF) break;
    }
    fclose(output);
  }
  return error ? report(path, "fmt", error) : 0;
}

typedef enum { RUN, CHECK, BUILD, FORMAT, FORMAT_CHECK } Mode;

// Takes ownership of the source file.
static int load(const Source *source, int binary, Mode mode, Program *program) {
  const char *path = source->path;
  int status = 0;
  if (binary) {
    const char *error = load_bytecode(source->file, program);
    if (error) status = report(path, "bytecode", error);
  } else {
    Diagnostic error;
    int formats = mode == FORMAT || mode == FORMAT_CHECK;
    if (!(formats ? check_syntax(source, open_file, &error) : compile_source(source, open_file, program, &error))) {
      report_compile(&error);
      status = FAILURE;
    } else if (formats) {
      status = format(path, source->file, mode == FORMAT_CHECK);
    }
  }
  fclose(source->file);
  return status;
}

static int process(const char *path, const char *output, int binary, Mode mode, Program *program) {
  size_t offset;
  const char *error = verify(program, &offset);
  if (!error && mode == CHECK) return 0;
  if (!error && mode == BUILD) return save(output, program);
  if (error) {
    fprintf(stderr, "%s: verify (byte %zu): %s\n", path, offset, error);
    return FAILURE;
  }
  Trace trace;
  error = run(program, &trace);
  if (!error) return 0;
  fflush(stdout);
  report_runtime(path, program, &trace, error, !binary);
  return FAILURE;
}

// Points to the help of the command that was used.
static int usage(const char *command, const char *message) {
  fprintf(stderr, "cauce: %s. See 'cauce help%s%s'\n", message, command ? " " : "", command ? command : "");
  return USAGE;
}

static int is_help(const char *argument) {
  return !strcmp(argument, "--help") || !strcmp(argument, "-h");
}

static int init_command(int count, char **arguments) {
  int library = 0;
  const char *folder = NULL;
  for (int i = 0; i < count; i++) {
    if (!strcmp(arguments[i], "--lib")) library = 1;
    else if (folder || arguments[i][0] == '-' || !*arguments[i]) return usage("init", "Expected one folder");
    else folder = arguments[i];
  }
  if (!folder) folder = ".";
  const char *error = create_package(folder, library);
  if (error) return report(folder, "init", error);
  int bare = !strcmp(folder, ".");
  printf("Created %s%scauce.toml\n", bare ? "" : folder, bare || folder[strlen(folder) - 1] == '/' ? "" : "/");
  return 0;
}

// Returns a negative number for another command.
static int package_command(const char *command, int count, char **arguments) {
  Diagnostic error;
  int ok, option = count && arguments[0][0] == '-';
  if (!strcmp(command, "install")) {
    int frozen = count == 1 && !strcmp(arguments[0], "--ci");
    if (count > frozen) return usage(command, "Unknown option");
    ok = install_packages(frozen, &error);
  } else if (!strcmp(command, "add")) {
    int named = count == 3 && !strcmp(arguments[1], "--as");
    if (option || (count != 1 && !named)) return usage(command, "Expected one package");
    ok = add_package(arguments[0], named ? arguments[2] : NULL, &error);
  } else if (!strcmp(command, "update")) {
    if (option || count > 1) return usage(command, "Expected the name of a dependency");
    ok = update_packages(count ? arguments[0] : NULL, &error);
  } else if (!strcmp(command, "vendor")) {
    if (count) return usage(command, "Too many arguments");
    ok = vendor_packages(&error);
  } else {
    return -1;
  }
  // The packages that it could download go before the error.
  fflush(stdout);
  if (!ok) report_compile(&error);
  return ok ? 0 : FAILURE;
}

int main(int argc, char **argv) {
  report_to(stderr);
  if (argc == 1 || is_help(argv[1])) return !print_help(NULL);
  if (!strcmp(argv[1], "help")) {
    if (argc > 3) return usage(NULL, "Expected one topic");
    return print_help(argc == 3 ? argv[2] : NULL) ? 0 : usage(NULL, "Unknown help topic");
  }
  const char *command = is_command(argv[1]) ? argv[1] : NULL;
  if (command && argc == 3 && is_help(argv[2])) return !print_help(command);
  if (command && !strcmp(command, "test")) {
    int status = test_command(argc - 2, argv + 2);
    return status < 0 ? usage(command, "Unknown option or wrong value") : status;
  }
  if (command && !strcmp(command, "init")) return init_command(argc - 2, argv + 2);
  int done = command ? package_command(command, argc - 2, argv + 2) : -1;
  if (done >= 0) return done;
  int start = command && !strcmp(command, "run");
  int check = command && !strcmp(command, "check");
  int fmt = command && !strcmp(command, "fmt");
  int fmt_check = fmt && argc == 4 && !strcmp(argv[2], "--check");
  int build = !command && argc == 4 && !strcmp(argv[2], "-o");
  if (start && (argc > 3 || (argc == 3 && argv[2][0] == '-'))) return usage(command, "Expected the name of a package");
  if (command && !start && argc != 3 && !fmt_check) return usage(command, "Expected one file");
  if (!command && argv[1][0] == '-') return usage(NULL, "Unknown option");
  if (!command && argc != 2 && !build) return usage(NULL, "Unknown command or too many arguments");
  const char *path = argv[build ? 1 : argc - 1];
  char program_path[sizeof ((Source *)0)->path];
  Diagnostic error;
  if (start) {
    if (argc == 3 && strpbrk(path, "/.") && strncmp(path, "extra/", 6)) return usage(command, "Expected the name of a package. Run a file without 'run'");
    if (!find_program(argc == 3 ? path : NULL, program_path, sizeof program_path, &error)) {
      report_compile(&error);
      return FAILURE;
    }
    path = program_path;
  }
  const char *suffix = strrchr(path, '.');
  int binary = suffix && !strcmp(suffix, ".cb");
  if (binary && (build || fmt)) return report(path, "CLI", "Expected source code");
  Source source = {0};
  if (!open_file(NULL, path, &source, &error)) {
    if (!command && !suffix && !strchr(path, '/')) return usage(NULL, "Unknown command");
    return report(path, "I/O", "Cannot open input file");
  }

  Program program = {0};
  Mode mode = check ? CHECK : build ? BUILD : fmt_check ? FORMAT_CHECK : fmt ? FORMAT : RUN;
  source.tests = mode != RUN && mode != BUILD;
  int status = load(&source, binary, mode, &program);
  if (!status && !fmt) status = process(path, argv[build ? 3 : 0], binary, mode, &program);
  release_program(&program);
  return status;
}
