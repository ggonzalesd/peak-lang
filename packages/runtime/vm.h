#ifndef CAUCE_VM_H
#define CAUCE_VM_H

#include "bytecode/program.h"

// El llamador verifica el programa antes de ejecutarlo.
const char *run(const Program *program, size_t *offset);

#endif
