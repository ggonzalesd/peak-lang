#define _XOPEN_SOURCE 700
#include "files.h"
#include "project/project.h"
#include <stdlib.h>
#include <string.h>

int open_file(const char *importer, const char *path, Source *source, Diagnostic *error) {
  int by_alias = *path == '@';
  int relative = !strncmp(path, "./", 2) || !strncmp(path, "../", 3);
  if (!importer) start_project(path);
  if (importer && !relative) {
    if (!resolve_import(importer, path, source->path, sizeof source->path, error)) return 0;
    path = source->path;
  }
  const char *slash = importer && relative ? strrchr(importer, '/') : NULL;
  int folder = slash ? (int)(slash - importer + 1) : 0;
  while (importer && !strncmp(path, "./", 2)) path += 2;
  if (path != source->path) {
    int size = snprintf(source->path, sizeof source->path, "%.*s%s", folder, folder ? importer : "", path);
    if (size < 0 || (size_t)size >= sizeof source->path) return 0;
  }
  source->file = fopen(source->path, "rb");
  if (!source->file) return 0;
  // Two paths can name the same file.
  char *real = realpath(source->path, NULL);
  snprintf(source->identity, sizeof source->identity, "%s", real ? real : source->path);
  free(real);
  if (importer && (relative || by_alias) && !same_package(importer, source->path)) {
    fclose(source->file);
    error->code = "C333";
    snprintf(error->message, sizeof error->message, "This file is in another package. Import the package by its name");
    return 0;
  }
  return 1;
}
