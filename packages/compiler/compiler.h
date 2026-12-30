#ifndef CAUCE_COMPILER_H
#define CAUCE_COMPILER_H

#include "bytecode/program.h"

typedef struct {
    unsigned line;
    char message[256];
} Diagnostic;

int compile_source(FILE *input, const char *path, Program *program, Diagnostic *error);

#endif
