#ifndef CAUCE_VM_H
#define CAUCE_VM_H

#include "bytecode/program.h"

// The caller must verify the program before running it.
const char *run(const Program *program, size_t *offset);

#endif
