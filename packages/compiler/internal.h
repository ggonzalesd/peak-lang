#ifndef CAUCE_COMPILER_INTERNAL_H
#define CAUCE_COMPILER_INTERNAL_H

#include "ast.h"
#include "ir.h"

// Memory lives until the current compile_source call ends.
void *allocate(size_t size);
void *grow(void *items, size_t count, size_t *capacity, size_t size);

// Append to an array with matching name_count and name_capacity variables.
#define APPEND(items, count, capacity, value) \
  ((items) = grow((items), (count), &(capacity), sizeof *(items)), (items)[(count)++] = (value))

_Noreturn void fail(const char *code, const char *format, ...);
_Noreturn void fail_at(Span span, const char *code, const char *format, ...);

Script *parse(const char *source, size_t length);
Module *check(const Script *script);
void generate(const Module *module, Program *program);

#endif
