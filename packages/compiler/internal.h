#ifndef CAUCE_COMPILER_INTERNAL_H
#define CAUCE_COMPILER_INTERNAL_H

#include "compiler.h"

size_t position(void);
void patch_byte(size_t field, unsigned char value);
void patch_length(size_t field, size_t start);
void prepend(const unsigned char *bytes, size_t count);
void emit(unsigned char byte);
_Noreturn void fail(const char *code, const char *format, ...);
void locate(Span span);
void compile_script(FILE *source);

#endif
