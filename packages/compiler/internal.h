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
_Noreturn void fail_with(const Diagnostic *error);
_Noreturn void fail_at(Span span, const char *code, const char *format, ...);

// Finds the imports of a file before parsing it. Skips any syntax error.
Item *scan_imports(const char *source, size_t length, unsigned file, size_t *count);
// The names of imported structs start a literal like the ones of the file.
Script *parse(const char *source, size_t length, unsigned file, const char **imported, size_t imported_count);

const Tree *load_modules(const Source *root, OpenSource open);
size_t count_files(void);
const char *file_path(size_t file);
int declares(const Item *item, const char *name);
// Follows chains of exports and updates module and name to the declaration.
// A builtin name returns the last import. Hidden reports a private name.
const Item *find_export(const Tree *tree, unsigned *module, const char **name, int *hidden);

Module *check(const Tree *tree);
void generate(const Module *module, Program *program);

#endif
