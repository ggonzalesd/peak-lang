#ifndef CAUCE_DIAGNOSTICS_H
#define CAUCE_DIAGNOSTICS_H

#include "compiler/compiler.h"
#include "runtime/vm.h"

void report_compile(const Diagnostic *error);
// Shows the source line only when the program was just compiled from it.
void report_runtime(const char *path, const Program *program, const Trace *trace, const char *message, int from_source);

#endif
