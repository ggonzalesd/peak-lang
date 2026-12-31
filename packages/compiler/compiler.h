#ifndef CAUCE_COMPILER_H
#define CAUCE_COMPILER_H

#include <stddef.h>
#include "bytecode/program.h"

// Lines and byte columns start at one. Offsets and lengths count source bytes.
typedef struct {
  size_t line, column, offset, length;
} Span;

typedef struct {
  const char *code;
  Span span;
  char path[4096];
  char message[256];
} Diagnostic;

// Overwrites the program. Release it after a successful call.
int compile_source(FILE *input, const char *path, Program *program, Diagnostic *error);

#endif
