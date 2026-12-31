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

// A package of cauce.lock. The hash is of the content, see hash_folder.
typedef struct {
  const char *source, *commit, *sha;
} Locked;

typedef struct {
  Locked *items;
  size_t count;
} Lock;

// Memory lives until the process ends, because every import can need it.
void *keep(size_t size);
char *print(const char *format, ...);

// Always returns zero.
int reject(Diagnostic *error, const char *path, Span span, const char *code, const char *format, ...);

int is_package_name(const char *text);
int is_version(const char *text);
// The user, the name and maybe the version, as in ana/router@3.4.0
int is_github(const char *text, int versioned);
// Why a source such as "workspace:" is not valid, or NULL.
const char *source_problem(const char *text, int catalog);

// Reads and checks a cauce.toml. Returns NULL after an error.
Manifest *read_manifest(const char *folder, const char *path, Diagnostic *error);

// Reads a cauce.lock. One that does not exist is empty.
int read_lock(const char *path, Lock *lock, Diagnostic *error);
const Locked *find_locked(const Lock *lock, const char *source);

const Entry *find_entry(const Manifest *manifest, const char *table, const char *key);

#endif
