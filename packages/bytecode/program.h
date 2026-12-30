#ifndef CAUCE_PROGRAM_H
#define CAUCE_PROGRAM_H

#include <stdint.h>
#include <stdio.h>

enum { LIMIT = 4096, SLOTS = 256 };
typedef struct {
    unsigned char code[LIMIT];
    size_t length;
} Program;

const char *load_bytecode(FILE *input, Program *program);
const char *save_bytecode(FILE *output, const Program *program);
const char *verify(const Program *program, size_t *offset);

#endif
