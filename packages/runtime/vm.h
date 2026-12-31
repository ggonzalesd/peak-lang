#ifndef CAUCE_VM_H
#define CAUCE_VM_H

#include "bytecode/program.h"

enum { MAX_TRACE = 5 };

// Where a program stopped, with the innermost calls first.
typedef struct {
  size_t offset;
  size_t calls[MAX_TRACE];
  unsigned call_count;  // Includes the calls that do not fit.
} Trace;

// The caller must verify the program before running it. The trace is only
// useful after an error.
const char *run(const Program *program, Trace *trace);

#endif
