#ifndef CAUCE_IR_H
#define CAUCE_IR_H

#include "compiler.h"
#include <stdint.h>

// Typed stack code with structured regions. Backends read this form and
// never look at the syntax tree.
typedef enum {
  IR_INTEGER, IR_TEXT, IR_BOOLEAN,
  IR_GET, IR_SET, IR_MOVE,
  IR_STRUCT, IR_FIELD, IR_SET_FIELD, IR_VARIANT,
  IR_FUNCTION, IR_CALL, IR_METHOD, IR_CALL_REFERENCE, IR_RETURN,
  IR_IF, IR_IF_VARIANT, IR_MATCH,
  IR_LOOP, IR_RANGE, IR_TEST, IR_BREAK, IR_CONTINUE,
  IR_UNWRAP, IR_PROPAGATE, IR_RECOVER,
  IR_READ_LINE, IR_WRITE, IR_WRITE_ERROR,
  IR_ADD, IR_SUBTRACT, IR_MULTIPLY,
  IR_EQUAL, IR_DIFFERENT, IR_LESS, IR_LESS_EQUAL, IR_GREATER, IR_GREATER_EQUAL,
} Operation;

typedef struct Instruction Instruction;

typedef struct {
  Instruction *first, *last;
} Region;

typedef struct {
  unsigned tag;
  unsigned payload;
  unsigned slot;  // Set only when the variant has a payload.
  Region body;
} Case;

struct Instruction {
  Operation op;
  unsigned type;  // Result type, or the matched payload in IR_IF_VARIANT.
  Span span;
  int64_t number;
  const char *text;
  // Variable slot, field, variant, function, argument count or loop distance.
  unsigned index;
  int flag;  // Bound method, bound error or inclusive range.
  unsigned *order;  // Source order of struct fields.
  unsigned count;
  Region body, otherwise;
  Case *cases;
  Instruction *next;
};

typedef enum { MODULE_VIEW, MODULE_STRUCT, MODULE_ENUM, MODULE_OPTION, MODULE_RESULT, MODULE_METHOD } ModuleKind;

typedef struct {
  ModuleKind kind;
  unsigned *members;  // Field types or variant payloads.
  unsigned count;
  unsigned function;
  int bound;
} ModuleType;

typedef struct {
  const char *name;
  unsigned *parameters;
  unsigned parameter_count;
  unsigned result;
  Region body;
} ModuleFunction;

// The first ModuleType has the type number FIRST_ENUM.
typedef struct {
  ModuleType *types;
  size_t type_count;
  int uses_types;
  ModuleFunction *functions;
  size_t function_count;
  Region main;
} Module;

#endif
