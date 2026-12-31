#ifndef CAUCE_PROGRAM_H
#define CAUCE_PROGRAM_H

#include <stdint.h>
#include <stdio.h>

enum { LIMIT = 4096, SLOTS = 256 };
enum { MAX_BLOCKS = 64, MAX_CALLS = 128 };
// Possible exits from a block. Branches can have more than one.
enum { FALLTHROUGH = 1, RETURNED = 2, BROKEN = 4, CONTINUED = 8 };

typedef enum { EMPTY, INTEGER, TEXT, BOOLEAN, FIRST_ENUM, LINE_OPTION = FIRST_ENUM, IO_ERROR, LINE_RESULT } Type;

// Native input refers to these standard enum specializations.
enum { MAX_TAGS = 8 };
enum { SUCCESS_TAG = 0, FAILURE_TAG = 1 };

static inline size_t read_size(const unsigned char *bytes) {
  return bytes[0] | (bytes[1] << 8);
}

typedef struct {
  unsigned char code[LIMIT];
  size_t length;
  // Computed by verification, never loaded from the bytecode file.
  unsigned char local_sites[LIMIT];
} Program;

const char *load_bytecode(FILE *input, Program *program);
const char *save_bytecode(FILE *output, const Program *program);
const char *verify(Program *program, size_t *offset);

#endif
