#ifndef CAUCE_IR_H
#define CAUCE_IR_H

#include "compiler.h"
#include <stdint.h>

// Typed stack code with structured regions. Backends read this form and
// never look at the syntax tree.
typedef enum {
  IR_INTEGER, IR_REAL, IR_TEXT, IR_BOOLEAN, IR_UNIT, IR_DROP,
  IR_GET, IR_SET, IR_ASSIGN, IR_MOVE,
  IR_STRUCT, IR_FIELD, IR_SET_FIELD, IR_VARIANT,
  IR_CALL, IR_METHOD, IR_CLOSURE, IR_CAPTURE, IR_BOX, IR_CALL_REFERENCE, IR_RETURN,
  IR_IF, IR_IF_VARIANT, IR_MATCH, IR_MATCH_VALUE,
  IR_LOOP, IR_RANGE, IR_TEST, IR_BREAK, IR_CONTINUE,
  IR_UNWRAP, IR_UNWRAP_OPTION, IR_PROPAGATE, IR_RECOVER,
  IR_READ_LINE, IR_TEXT_METHOD, IR_EACH,
  IR_LIST, IR_FILL, IR_LIST_METHOD, IR_INDEX, IR_INDEX_ARRAY, IR_INDEX_KEEP, IR_SET_INDEX, IR_EACH_ITEM, IR_DUPLICATE, IR_NATIVE, IR_WRITE, IR_WRITE_ERROR,
  IR_SELECTED, IR_CASE, IR_TITLE, IR_EVENT, IR_ASSERT, IR_STOPS, IR_PRINTS,
  IR_ADD, IR_SUBTRACT, IR_MULTIPLY, IR_DIVIDE, IR_REMAINDER,
  IR_BIT_AND, IR_BIT_OR, IR_BIT_XOR, IR_SHIFT_LEFT, IR_SHIFT_RIGHT, IR_BIT_NOT,
  IR_NEGATE, IR_NOT, IR_AND, IR_OR, IR_CONCAT,
  IR_CONVERT, IR_CONVERT_CHECKED, IR_WRAP, IR_PARSE, IR_FORMAT, IR_HASH, IR_ARRANGE,
  IR_EQUAL, IR_DIFFERENT, IR_LESS, IR_LESS_EQUAL, IR_GREATER, IR_GREATER_EQUAL,
} Operation;

typedef struct Instruction Instruction;

// A top-level variable becomes global when a function uses it.
typedef struct {
  int used;
  unsigned index, type;
} Global;

// A variable that a function captures and that changes afterwards lives in a
// record, so that both see the same value. Others are copied.
typedef struct {
  int captured, assigned, shared;
  unsigned value, type;  // Types of the variable and of the record.
} Box;

typedef struct {
  Instruction *first, *last;
} Region;

typedef struct {
  unsigned tag;
  unsigned payload;
  unsigned slot;  // Set only when the variant has a payload.
  Region test;    // Gives a bool in IR_MATCH_VALUE. Empty in the arm of the rest.
  Region body;
} Case;

struct Instruction {
  Operation op;
  unsigned type;  // Result type, or the matched payload in IR_IF_VARIANT.
  unsigned operand;  // Compared, converted or counted number type.
  Span span;
  int64_t number;
  double real;
  const char *text;
  // Variable slot, captured value, field, variant, function, value count or loop distance.
  unsigned index;
  // Bound method, bound error, inclusive range, integer above the i64 range,
  // function with captured values, use of a captured one or box without opening it.
  int flag;
  unsigned *order;  // Source order of struct fields or arguments.
  unsigned count;
  const Global *global;  // Set for top-level variables.
  const Box *box;        // Set for variables that can change.
  Region body, otherwise;
  Case *cases;
  Instruction *next;
};

// Views and types with unknown parts exist only in the checker.
typedef enum { MODULE_VIEW, MODULE_STRUCT, MODULE_ENUM, MODULE_OPTION, MODULE_RESULT, MODULE_METHOD, MODULE_LIST, MODULE_ARRAY, MODULE_FUNCTION } ModuleKind;

typedef struct {
  ModuleKind kind;
  unsigned *members;  // Field types, variant payloads, or what a function takes and returns.
  unsigned count;
  unsigned length;  // Of an array.
  unsigned function;
  int bound;
} ModuleType;

typedef struct {
  const char *name;
  unsigned *parameters;
  unsigned parameter_count;
  unsigned result;
  Region body;
  int skipped;  // A generic function. Only its versions are in the program.
  unsigned first_slot;  // One if it reserved a slot for captured values and has none.
} ModuleFunction;

// The first ModuleType has the type number FIRST_ENUM.
typedef struct {
  ModuleType *types;
  size_t type_count;
  ModuleFunction *functions;
  size_t function_count;
  unsigned *globals;  // Types by global index.
  size_t global_count;
  Test *tests;
  size_t test_count;
  Region main;
} Module;

#endif
