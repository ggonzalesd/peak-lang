#ifndef CAUCE_NUMBER_H
#define CAUCE_NUMBER_H

#include "program.h"

// An f32 keeps its value in real, rounded after every operation.
// A u64 stores its bits in integer.
typedef union {
  int64_t integer;
  double real;
} Number;

enum { NUMBER_TEXT = 40 };

static inline int is_float(unsigned type) {
  return type == F32 || type == F64;
}

static inline int is_unsigned(unsigned type) {
  return type >= U8 && type <= U64;
}

static inline int is_integer(unsigned type) {
  return type == INTEGER || (type >= I8 && type <= U64);
}

static inline int is_number(unsigned type) {
  return is_integer(type) || is_float(type);
}

// These types print directly. Others need a conversion to text first.
static inline int is_printable(unsigned type) {
  return type && type < CHAR && type != U64 && !is_float(type);
}

// These also know char, which holds a code point and converts to integers.
const char *number_name(unsigned type);
unsigned number_type(const char *name);
unsigned number_bits(unsigned type);
int64_t number_minimum(unsigned type);
int64_t number_maximum(unsigned type);  // The bits of the value for u64.

// Set large when an unsigned value exceeds the i64 range.
int number_fits(int64_t value, int large, unsigned type);
// True when every value of the first integer type exists in the second.
int number_widens(unsigned from, unsigned to);

// Operators use their bytecode instruction. These return an error or NULL.
const char *number_operate(unsigned type, unsigned char operator, Number left, Number right, Number *result);
int number_compare(unsigned type, unsigned char operator, Number left, Number right);

Number number_wrap(Number value, unsigned type);
int number_convert(Number value, unsigned from, unsigned to, Number *result);
void number_format(Number value, unsigned type, char text[NUMBER_TEXT]);
typedef enum { PARSED, PARSE_INVALID, PARSE_RANGE } ParseStatus;
ParseStatus number_parse(const char *text, unsigned type, Number *result);

#endif
