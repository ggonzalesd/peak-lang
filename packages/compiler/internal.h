#ifndef CAUCE_COMPILER_INTERNAL_H
#define CAUCE_COMPILER_INTERNAL_H

#include "compiler.h"

void emit(unsigned char byte);
_Noreturn void fail(const char *message);
void compile_script(FILE *source, Diagnostic *error);

#endif
