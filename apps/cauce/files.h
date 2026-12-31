#ifndef CAUCE_FILES_H
#define CAUCE_FILES_H

#include "compiler/compiler.h"

// Follows OpenSource. A NULL importer opens the path as it is.
int open_file(const char *importer, const char *path, Source *source, Diagnostic *error);

#endif
