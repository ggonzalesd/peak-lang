#ifndef CAUCE_PROJECT_H
#define CAUCE_PROJECT_H

#include "compiler/compiler.h"

// Paths are absolute and without links, except the ones that are shown.

// Finds the file of an import by the name of a package or by an alias, such as
// "users" or "@/config.cau". Writes a path to show, or fills the error and
// returns zero. An error without a code means that no cauce.toml applies.
int resolve_import(const char *importer, const char *name, char *path, size_t size, Diagnostic *error);

// Checks that a file is in the package of the importer. Files without a
// cauce.toml can import any other.
int same_package(const char *importer, const char *target);

// Finds the src/main.cau of a member of the workspace, or of the package of
// the current folder without a name.
int find_program(const char *member, char *path, size_t size, Diagnostic *error);

// Creates cauce.toml and its first file in a folder. Returns a message if it fails.
const char *create_package(const char *folder, int library);

#endif
