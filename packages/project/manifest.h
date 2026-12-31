#ifndef CAUCE_MANIFEST_H
#define CAUCE_MANIFEST_H

#include "compiler/compiler.h"

typedef struct {
  const char *text;
  Span span;
} Word;

typedef struct {
  const char *table;  // Such as "catalogs.old".
  Word key;
  Word *values;
  size_t count;
} Entry;

typedef struct Manifest {
  const char *path;    // Shown in errors.
  const char *folder;  // Absolute.
  Entry *entries;
  size_t count;
  const char *name;  // NULL without a [package].
  int workspace;
} Manifest;

// Memory lives until the process ends, because every import can need it.
void *keep(size_t size);
char *print(const char *format, ...);

// Always returns zero.
int reject(Diagnostic *error, const char *path, Span span, const char *code, const char *format, ...);

int is_package_name(const char *text);

// Reads and checks a cauce.toml. Returns NULL after an error.
Manifest *read_manifest(const char *folder, const char *path, Diagnostic *error);

const Entry *find_entry(const Manifest *manifest, const char *table, const char *key);

#endif
