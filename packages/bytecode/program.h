#ifndef CAUCE_PROGRAM_H
#define CAUCE_PROGRAM_H

#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

enum { MAX_BLOCKS = 64, MAX_CALLS = 2000 };
// Possible exits from a block. Branches can have more than one.
enum { FALLTHROUGH = 1, RETURNED = 2, BROKEN = 4, CONTINUED = 8 };

// INTEGER is i64. The gap leaves room for more primitive types.
typedef enum {
  EMPTY, INTEGER, TEXT, BOOLEAN, I8, I16, I32, U8, U16, U32, U64, F32, F64, CHAR, VOID = 31,
  FIRST_ENUM, LINE_OPTION = FIRST_ENUM, IO_ERROR, LINE_RESULT, WRITE_RESULT, CAST_ERROR, PARSE_ERROR, INDEX_ERROR,
} Type;

// Input, output and conversions refer to these standard enum specializations.
// A value stores one tag byte per nested enum.
enum { MAX_TAGS = 8, MAX_MEMBERS = 255 };
enum { SUCCESS_TAG = 0, FAILURE_TAG = 1 };

// Kinds: R struct, Q enum, q Option, d Result, M method reference, l list,
// a array and c function. Lists and arrays have one member, the element type.
// The members of a function are what it takes and then what it returns.
typedef struct {
  unsigned char kind;
  int bound;
  unsigned function;
  unsigned height;
  unsigned count;
  unsigned *members;
  unsigned length;  // Of an array.
} TypeInfo;

typedef struct {
  unsigned *parameters;
  unsigned parameter_count;
  unsigned result;
  unsigned slots;
  size_t operands;  // Maximum operand stack depth.
  size_t start, end;
} FunctionInfo;

// Only a program compiled with its tests has them. A group is a describe.
typedef enum { TEST_NORMAL, TEST_SKIP, TEST_ONLY, TEST_TODO, TEST_FAILING, TEST_GROUP } TestKind;

typedef struct {
  TestKind kind;
  unsigned depth;  // Number of groups around it.
  int has_cases;
  char *name;
  char *reason, *stops;  // Optional.
  unsigned timeout;      // In milliseconds, or zero for the default.
} Test;

// What a running test tells the runner. The last three end the program.
typedef enum { TEST_WAITING, TEST_STARTED, TEST_PASSED, TEST_SKIPPED, TEST_NO_CASE } TestEvent;

// How a block that must stop started: assert.stops or assert.fails.
typedef enum { EXPECT_STOP, EXPECT_ERROR } Expectation;

typedef struct {
  // Everything after the header, exactly as stored in the file.
  unsigned char *code;
  size_t length;
  // Source positions of the instructions, or NULL. Only error messages use
  // them, so verify ignores them and find_position checks every byte.
  unsigned char *positions;
  size_t positions_length;
  // Computed by verification, never loaded from the bytecode file.
  TypeInfo *types;  // The first entry has the type number FIRST_ENUM.
  size_t type_count;
  FunctionInfo *functions;
  size_t function_count;
  unsigned *globals;  // Types of the variables shared with functions.
  size_t global_count;
  FunctionInfo main;
  const struct Native **natives;  // C functions by the index in the code.
  size_t native_count;
  unsigned char *local_sites;
  Test *tests;  // Never stored in a file.
  size_t test_count;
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

// Zigzag places the sign in the lowest bit.
static inline int64_t zigzag(uint64_t raw) {
  return raw & 1 ? -(int64_t)(raw >> 1) - 1 : (int64_t)(raw >> 1);
}

static inline uint64_t read_raw(const unsigned char *code, size_t *pc) {
  uint64_t raw = 0;
  for (unsigned shift = 0;; shift += 7) {
    unsigned char byte = code[(*pc)++];
    raw |= (uint64_t)(byte & 127) << shift;
    if (byte < 128) return raw;
  }
}

// The eight little-endian bytes of a float.
static inline int64_t read_bits(const unsigned char *code, size_t *pc) {
  uint64_t bits = 0;
  for (unsigned shift = 0; shift < 64; shift += 8) bits |= (uint64_t)code[(*pc)++] << shift;
  return (int64_t)bits;
}

typedef struct {
  const char *path;  // Not terminated.
  unsigned path_length, line, column;
} SourcePosition;

// Returns zero if the program does not store the position of the instruction.
int find_position(const Program *program, size_t offset, SourcePosition *position);

// Start with a zeroed Program. Release it after use, including after errors.
const char *load_bytecode(FILE *input, Program *program);
const char *save_bytecode(FILE *output, const Program *program);
const char *verify(Program *program, size_t *offset);
void release_analysis(Program *program);
void release_program(Program *program);

#endif
