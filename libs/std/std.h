#ifndef PEAK_STD_H
#define PEAK_STD_H

#include "bytecode/native.h"

// Each module is a folder with an index.peak, included in the binary, and an
// optional native.c with a table that ends with an empty name.
extern const Native log_natives[];
extern const Native math_natives[];
extern const Native random_natives[];

// Returns the Peak source of a module such as std/math, or NULL.
const char *std_source(const char *name);

#endif
