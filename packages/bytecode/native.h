#ifndef CAUCE_NATIVE_H
#define CAUCE_NATIVE_H

#include "number.h"

enum { MAX_NATIVE_PARAMETERS = 4 };

// A C function that a std module declares with native fn. For now it only
// takes and returns numbers.
typedef struct Native {
  const char *name;  // Module and function, as in std/math.sqrt.
  Type result;
  Type parameters[MAX_NATIVE_PARAMETERS];  // Unused ones are EMPTY.
  Number (*call)(const Number *arguments);
} Native;

// Implemented by libs/std. Returns NULL if the function does not exist.
const Native *find_native(const char *name, size_t length);

static inline unsigned native_count(const Native *native) {
  unsigned count = 0;
  while (count < MAX_NATIVE_PARAMETERS && native->parameters[count]) count++;
  return count;
}

#endif
