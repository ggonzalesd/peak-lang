#ifndef CAUCE_STORE_H
#define CAUCE_STORE_H

#include "manifest.h"

// Packages from GitHub: how they are downloaded, checked and stored. A source
// is a text such as github:ana/router@3.4.0.

const char *real_path(const char *path);
const char *parent(const char *path);
int exists(const char *folder, const char *file);
int create_folders(const char *path);

// The SHA-256 of the names and contents of all the files. Returns NULL and a
// reason if there is something that is not a file or a folder.
const char *hash_folder(const char *folder, const char **reason);

// Where a package is in the cache of the user. NULL without a home folder.
const char *cached_folder(const char *source, const char *sha);
// Where a package is in the vendor of a project.
const char *vendored_folder(const char *project, const char *source);

// Downloads the tag of a source to the cache and returns its folder. Returns
// NULL and a reason if it fails, also if a locked package is not the same.
const char *download(const char *source, const Locked *expected, Locked *found, const char **reason);

// The highest version among the tags, without the ones like 2.0.0-beta.
// Takes a source with or without a version.
const char *latest_version(const char *source, const char **reason);
int is_newer(const char *version, const char *old);

// Returns zero if it fails. Deletes what it wrote.
int copy_folder(const char *from, const char *to);
int remove_folder(const char *folder);

#endif
