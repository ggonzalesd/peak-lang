#ifndef CAUCE_PROGRAM_H
#define CAUCE_PROGRAM_H

#include <stdint.h>
#include <stdio.h>

enum { LIMIT = 4096, SLOTS = 256 };
enum { MAX_BLOCKS = 64, MAX_CALLS = 128 };
// Possible exits from a block. Branches can have more than one.
enum { FALLTHROUGH = 1, RETURNED = 2, BROKEN = 4, CONTINUED = 8 };

typedef enum { EMPTY, INTEGER, TEXT, BOOLEAN, OPTIONAL_TEXT, FIRST_ENUM } Type;

static inline size_t read_size(const unsigned char *bytes) {
  return bytes[0] | (bytes[1] << 8);
}

typedef struct {
  unsigned char code[LIMIT];
  size_t length;
} Program;

const char *load_bytecode(FILE *input, Program *program);
const char *save_bytecode(FILE *output, const Program *program);
const char *verify(const Program *program, size_t *offset);

#endif
