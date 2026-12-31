#ifndef CAUCE_DERIVE_H
#define CAUCE_DERIVE_H

#include "ast.h"

typedef enum { DERIVE_ENCODE, DERIVE_DECODE } Derive;

// Fills the two items of an impl that a program could write by hand, the
// header and its method. The fields of the type decide the code.
void derive(const Item *type, Derive interface, Span span, Item items[2]);

// The names of std/data that the code uses. A program cannot write them.
Item derive_import(void);

#endif
