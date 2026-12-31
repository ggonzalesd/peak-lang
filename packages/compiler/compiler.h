#ifndef CAUCE_COMPILER_H
#define CAUCE_COMPILER_H

#include <stddef.h>
#include "bytecode/program.h"

// Lines and byte columns start at one. Offsets and lengths count source bytes.
// The file is a number private to the compiler.
typedef struct {
  size_t line, column, offset, length;
  unsigned file;
} Span;

typedef struct {
  const char *code;
  Span span;
  char path[4096];
  char message[256];
} Diagnostic;

typedef struct {
  FILE *file;
  char path[4096];      // Shown in diagnostics.
  char identity[4096];  // Equal for two paths of the same file.
  int tests;            // Keep the tests of the root file.
} Source;

// Opens the path that an import names, relative to the importing file.
// Returns zero if it cannot. The compiler closes the file.
typedef int (*OpenSource)(const char *importer, const char *path, Source *source);

// Overwrites the program. Release it after a successful call. Without an open
// function only std modules can be imported. The caller closes the root file.
int compile_source(const Source *root, OpenSource open, Program *program, Diagnostic *error);

// Only finds syntax errors and imports that do not exist.
int check_syntax(const Source *root, OpenSource open, Diagnostic *error);

#endif
