#define _XOPEN_SOURCE 700
#include "files.h"
#include <stdlib.h>
#include <string.h>

int open_file(const char *importer, const char *path, Source *source) {
  const char *slash = importer ? strrchr(importer, '/') : NULL;
  int folder = slash ? (int)(slash - importer + 1) : 0;
  while (importer && !strncmp(path, "./", 2)) path += 2;
  int size = snprintf(source->path, sizeof source->path, "%.*s%s", folder, folder ? importer : "", path);
  if (size < 0 || (size_t)size >= sizeof source->path) return 0;
  source->file = fopen(source->path, "rb");
  if (!source->file) return 0;
  // Two paths can name the same file.
  char *real = realpath(source->path, NULL);
  snprintf(source->identity, sizeof source->identity, "%s", real ? real : source->path);
  free(real);
  return 1;
}
