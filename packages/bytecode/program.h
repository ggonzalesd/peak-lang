#ifndef CAUCE_PROGRAM_H
#define CAUCE_PROGRAM_H

#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

enum { MAX_BLOCKS = 64, MAX_CALLS = 2000 };
// Possible exits from a block. Branches can have more than one.
enum { FALLTHROUGH = 1, RETURNED = 2, BROKEN = 4, CONTINUED = 8 };

typedef enum { EMPTY, INTEGER, TEXT, BOOLEAN, VOID, FIRST_ENUM, LINE_OPTION = FIRST_ENUM, IO_ERROR, LINE_RESULT, WRITE_RESULT } Type;

// Native input and output refer to these standard enum specializations.
// A value stores one tag byte per nested enum.
enum { MAX_TAGS = 8, MAX_MEMBERS = 255 };
enum { SUCCESS_TAG = 0, FAILURE_TAG = 1 };

// Kinds: R struct, Q enum, q Option, d Result, M method reference.
typedef struct {
  unsigned char kind;
  int bound;
  unsigned function;
  unsigned height;
  unsigned count;
  unsigned *members;
} TypeInfo;

typedef struct {
  unsigned *parameters;
  unsigned parameter_count;
  unsigned result;
  unsigned slots;
  size_t operands;  // Maximum operand stack depth.
  size_t start, end;
} FunctionInfo;

typedef struct {
  // Everything after the header, exactly as stored in the file.
  unsigned char *code;
  size_t length;
  // Computed by verification, never loaded from the bytecode file.
  TypeInfo *types;  // The first entry has the type number FIRST_ENUM.
  size_t type_count;
  FunctionInfo *functions;
  size_t function_count;
  unsigned *globals;  // Types of the variables shared with functions.
  size_t global_count;
  FunctionInfo main;
  unsigned char *local_sites;
} Program;

// Operands use little-endian base 128 with at most 32 significant bits.
// Only call these on verified code.
unsigned read_long_operand(const unsigned char *code, size_t *pc);

static inline unsigned read_operand(const unsigned char *code, size_t *pc) {
  unsigned value = code[*pc];
  if (value > 127) return read_long_operand(code, pc);
  ++*pc;
  return value;
}

// Start with a zeroed Program. Release it after use, including after errors.
const char *load_bytecode(FILE *input, Program *program);
const char *save_bytecode(FILE *output, const Program *program);
const char *verify(Program *program, size_t *offset);
void release_analysis(Program *program);
void release_program(Program *program);

#endif
