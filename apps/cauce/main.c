#include "diagnostics.h"
#include "files.h"
#include "runtime/vm.h"
#include "formatter/formatter.h"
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
    if (!compile_source(source, open_file, program, &error)) {
      report_compile(&error);
      status = FAILURE;
    } else if (mode == FORMAT || mode == FORMAT_CHECK) {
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

static int usage(void) {
  fprintf(stderr, "Usage: cauce [check] file | cauce source -o output | cauce fmt [--check] file | "
                  "cauce test [--filter text] [--ci] [path...]\n");
  return USAGE;
}

int main(int argc, char **argv) {
  report_to(stderr);
  if (argc > 1 && !strcmp(argv[1], "test")) {
    int status = test_command(argc - 2, argv + 2);
    return status < 0 ? usage() : status;
  }
  int check = argc > 1 && !strcmp(argv[1], "check");
  int fmt = argc > 1 && !strcmp(argv[1], "fmt");
  int fmt_check = fmt && argc == 4 && !strcmp(argv[2], "--check");
  int build = !check && !fmt && argc == 4 && !strcmp(argv[2], "-o");
  if ((check && argc != 3) || (fmt && !fmt_check && argc != 3) ||
    (!check && !fmt && argc != 2 && !build)) return usage();
  const char *path = argv[build ? 1 : argc - 1];
  const char *suffix = strrchr(path, '.');
  int binary = suffix && !strcmp(suffix, ".cb");
  if (binary && (build || fmt)) return report(path, "CLI", "Expected source code");
  Source source = {0};
  if (!open_file(NULL, path, &source)) return report(path, "I/O", "Cannot open input file");

  Program program = {0};
  Mode mode = check ? CHECK : build ? BUILD : fmt_check ? FORMAT_CHECK : fmt ? FORMAT : RUN;
  source.tests = mode != RUN && mode != BUILD;
  int status = load(&source, binary, mode, &program);
  if (!status && !fmt) status = process(path, argv[build ? 3 : 0], binary, mode, &program);
  release_program(&program);
  return status;
}
