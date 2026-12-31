#ifndef CAUCE_VM_H
#define CAUCE_VM_H

#include "bytecode/program.h"
#include <signal.h>

enum { MAX_TRACE = 5 };

// Where a program stopped, with the innermost calls first.
typedef struct {
  size_t offset;
  size_t calls[MAX_TRACE];
  unsigned call_count;  // Includes the calls that do not fit.
  const char *detail;   // Both sides of a failed assert, or empty. NULL after other errors.
  TestEvent event;      // The last one.
  char title[256];      // Name of the current case of a test.
} Trace;

// The caller must verify the program before running it. The trace is only
// useful after an error.
const char *run(const Program *program, Trace *trace);

// A signal handler can set it to stop the program that is running.
extern volatile sig_atomic_t interrupted;

// Runs the code before a test and then the test. Only a test with cases uses
// their number.
const char *run_test(const Program *program, unsigned test, unsigned number, Trace *trace);

#endif
