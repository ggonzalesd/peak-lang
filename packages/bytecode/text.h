#ifndef CAUCE_TEXT_H
#define CAUCE_TEXT_H

#include "program.h"

// Text is UTF-8 without zero bytes. Positions count characters, not bytes.
typedef enum {
  TEXT_LENGTH, TEXT_BYTE_LENGTH, TEXT_IS_EMPTY, TEXT_CONTAINS, TEXT_STARTS_WITH, TEXT_ENDS_WITH,
  TEXT_INDEX_OF, TEXT_SLICE, TEXT_TRIM, TEXT_TO_UPPER, TEXT_TO_LOWER, TEXT_REPLACE, TEXT_REPEAT, TEXT_CHARS, TEXT_BYTES, TEXT_SPLIT, TEXT_METHODS,
} TextOperation;

typedef struct {
  const char *name;
  int property;  // Read without parentheses.
  unsigned count;
  Type parameters[2];
  Type result;
  enum { PLAIN, OPTIONAL, LISTED } wrapper;  // The result can be in an Option or a list.
} TextMethod;

extern const TextMethod text_methods[TEXT_METHODS];

enum { CHARACTER_BYTES = 5 };

// Any code point except zero and the surrogates.
int valid_character(int64_t point);
// Returns the bytes read. An invalid byte reads as U+FFFD.
size_t decode_character(const char *text, unsigned *point);
size_t encode_character(unsigned point, char text[CHARACTER_BYTES]);
// Covers the Latin, Greek and Cyrillic letters. The size never changes.
unsigned change_case(unsigned point, int upper);

#endif
