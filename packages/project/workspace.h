#ifndef CAUCE_WORKSPACE_H
#define CAUCE_WORKSPACE_H

#include "manifest.h"

typedef struct {
  Manifest **items;
  size_t count, capacity;
} Members;

// Finds the folder of a package from GitHub. Returns NULL after an error,
// which points to the value of the manifest that asked for it.
typedef const char *(*FindSource)(const Manifest *manifest, const Word *value, const char *source, Diagnostic *error);

const char *shown(const char *path);
const char *package_folder(const char *folder);
Manifest *load_manifest(const char *folder, Diagnostic *error);
// The next call reads them again.
void forget_manifests(void);

// The workspace of a package can be the package itself. Returns NULL without
// an error code if there is none, or if the package is not one of its members.
Manifest *find_workspace(const Manifest *manifest, Members *members, Diagnostic *error);

// Follows the source of a dependency to the manifest of its package.
const Manifest *find_dependency(const Manifest *manifest, const Entry *entry, FindSource find, Diagnostic *error);

// A package inside this folder cannot see what is outside, such as the
// workspace that has it in vendor.
void isolate(const char *folder);

// The folder of the cauce.lock for a package: its workspace, or its own.
const char *lock_folder(const Manifest *manifest, Diagnostic *error);

#endif
