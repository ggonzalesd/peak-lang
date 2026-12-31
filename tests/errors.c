// Checks the programs of tests/errors, which must not compile or must stop.
// Each one follows a comment with its error:
//
//   // error 1:9-13 C001: Unknown variable 'price'
//   // stops 1:20: Integer overflow
//
// Lines count from the program and 9-13 are the marked columns. With --update
// the comments are written again from the current errors.
#define _XOPEN_SOURCE 700
#include "cauce/files.h"
#include "compiler/lexer.h"
#include "runtime/vm.h"
#include <stdlib.h>
#include <string.h>

static unsigned total, failures;

static int is_header(const char *line) {
  return !strncmp(line, "// error ", 9) || !strncmp(line, "// stops ", 9);
}

static const char *next_line(const char *line) {
  const char *end = strchr(line, '\n');
  return end ? end + 1 : line + strlen(line);
}

// Writes the comment that describes what happens to the program.
static void describe(const char *path, const char *text, size_t length, char *result, size_t size) {
  Source source = {0};
  Program program = {0};
  Diagnostic error;
  // The program can import the files next to it, or itself to form a cycle.
  if (!open_file(NULL, path, &source, &error)) {
    perror(path);
    exit(1);
  }
  fclose(source.file);
  source.tests = 1;
  source.file = tmpfile();
  if (!source.file || fwrite(text, 1, length, source.file) != length) {
    perror("Cannot write a temporary file");
    exit(1);
  }
  rewind(source.file);
  int ok = compile_source(&source, open_file, &program, &error);
  fclose(source.file);
  if (!ok) {
    int used = snprintf(result, size, "// error %zu:%zu", error.span.line, error.span.column);
    if (error.span.length > 1)
      used += snprintf(result + used, size - used, "-%zu", error.span.column + error.span.length - 1);
    snprintf(result + used, size - used, " %s: %s", error.code, error.message);
    return;
  }
  size_t offset;
  Trace trace;
  const char *failure = verify(&program, &offset);
  if (failure) {
    snprintf(result, size, "The bytecode is not valid: %s", failure);
  } else if ((failure = run(&program, &trace))) {
    SourcePosition position = {0};
    find_position(&program, trace.offset, &position);
    snprintf(result, size, "// stops %u:%u: %s", position.line, position.column, failure);
  } else {
    snprintf(result, size, "It ends without errors");
  }
  release_program(&program);
}

static int check_file(const char *path, int update) {
  FILE *file = fopen(path, "rb");
  size_t length;
  char *input = file ? read_source(file, &length) : NULL;
  char *text = input ? calloc(length + 1, 1) : NULL;
  if (file) fclose(file);
  if (!text) {
    fprintf(stderr, "%s: Cannot read the file\n", path);
    free(input);
    return 0;
  }
  memcpy(text, input, length);
  free(input);
  FILE *output = update ? fopen(path, "wb") : NULL;
  if (update && !output) {
    fprintf(stderr, "%s: Cannot write the file\n", path);
    free(text);
    return 0;
  }
  const char *line = text;
  while (*line && !is_header(line)) line = next_line(line);
  if (output) fwrite(text, 1, line - text, output);
  while (*line) {
    const char *header = line, *start = next_line(line), *end = start;
    for (line = start; *line && !is_header(line); line = next_line(line)) {}
    // The blank lines before the next case are not part of the program.
    for (const char *c = start; c < line; c++)
      if (*c != '\n') end = c + 1;
    if (end < line) end++;
    char actual[1024];
    describe(path, start, end - start, actual, sizeof actual);
    size_t size = start - header - (start > header && start[-1] == '\n');
    int same = strlen(actual) == size && !memcmp(actual, header, size);
    total++;
    if (output) {
      if (!same && !is_header(actual)) same = -1;
      if (same < 0) fwrite(header, 1, line - header, output);
      else fprintf(output, "%s\n%.*s", actual, (int)(line - start), start);
    }
    if (same > 0 || (output && !same)) continue;
    failures++;
    unsigned number = 1;
    for (const char *c = text; c < header; c++) number += *c == '\n';
    fprintf(stderr, "%s:%u:\n  expected: %.*s\n  actual:   %s\n", path, number, (int)size, header, actual);
  }
  if (output) fclose(output);
  free(text);
  return 1;
}

int main(int argc, char **argv) {
  int update = argc > 1 && !strcmp(argv[1], "--update");
  for (int i = 1 + update; i < argc; i++)
    if (!check_file(argv[i], update)) failures++;
  printf("%u error cases, %u failed\n", total, failures);
  return failures || !total;
}
