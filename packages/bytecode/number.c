#include "number.h"
#include "text.h"
#include <ctype.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>

static const char *const names[] = {
  [INTEGER] = "int", [I8] = "i8", [I16] = "i16", [I32] = "i32",
  [U8] = "u8", [U16] = "u16", [U32] = "u32", [U64] = "u64", [F32] = "f32", [F64] = "float", [CHAR] = "char",
};

const char *number_name(unsigned type) {
  return names[type];
}

unsigned number_type(const char *name) {
  if (!strcmp(name, "i64")) return INTEGER;
  if (!strcmp(name, "f64")) return F64;
  for (unsigned type = 1; type < sizeof names / sizeof *names; type++)
    if (names[type] && !strcmp(name, names[type])) return type;
  return EMPTY;
}

unsigned number_bits(unsigned type) {
  switch (type) {
    case I8: case U8: return 8;
    case I16: case U16: return 16;
    case I32: case U32: case F32: return 32;
    default: return 64;
  }
}

int64_t number_minimum(unsigned type) {
  if (is_unsigned(type)) return 0;
  return type == INTEGER ? INT64_MIN : -((int64_t)1 << (number_bits(type) - 1));
}

int64_t number_maximum(unsigned type) {
  if (type == U64) return -1;
  if (type == INTEGER) return INT64_MAX;
  return ((int64_t)1 << (number_bits(type) - !is_unsigned(type))) - 1;
}

int number_fits(int64_t value, int large, unsigned type) {
  if (type == U64) return large || value >= 0;
  return !large && value >= number_minimum(type) && value <= number_maximum(type);
}

int number_widens(unsigned from, unsigned to) {
  if (from == to) return 1;
  if (from == CHAR || to == CHAR) return to != CHAR && number_bits(to) >= 32;
  unsigned before = number_bits(from), after = number_bits(to);
  return is_unsigned(from) ? before < after : !is_unsigned(to) && before <= after;
}

static double narrow(unsigned type, double value) {
  return type == F32 ? (float)value : value;
}

Number number_wrap(Number value, unsigned type) {
  unsigned unused = 64 - number_bits(type);
  uint64_t bits = (uint64_t)value.integer << unused;
  // Gcc shifts signed integers arithmetically.
  return (Number){ is_unsigned(type) ? (int64_t)(bits >> unused) : (int64_t)bits >> unused };
}

static double operate_real(unsigned char operator, double left, double right) {
  switch (operator) {
    case '+': return left + right;
    case '-': return left - right;
    case '*': return left * right;
    case '/': return left / right;
    case '%': return fmod(left, right);
    default: return -left;
  }
}

const char *number_operate(unsigned type, unsigned char operator, Number left, Number right, Number *result) {
  static const char overflow[] = "Integer overflow";
  if (is_float(type)) {
    result->real = narrow(type, operate_real(operator, left.real, right.real));
    return NULL;
  }
  int64_t a = left.integer, b = right.integer, value = 0;
  uint64_t bits = 0;
  int failed = 0, wide = type == U64;
  switch (operator) {
    case '+': failed = wide ? __builtin_add_overflow((uint64_t)a, (uint64_t)b, &bits) : __builtin_add_overflow(a, b, &value); break;
    case '-': failed = wide ? __builtin_sub_overflow((uint64_t)a, (uint64_t)b, &bits) : __builtin_sub_overflow(a, b, &value); break;
    case '*': failed = wide ? __builtin_mul_overflow((uint64_t)a, (uint64_t)b, &bits) : __builtin_mul_overflow(a, b, &value); break;
    case '/':
    case '%':
      if (!b) return "Division by zero";
      if (wide) {
        bits = operator == '/' ? (uint64_t)a / (uint64_t)b : (uint64_t)a % (uint64_t)b;
      } else if (b == -1) {
        // The processor traps on INT64_MIN / -1.
        if (operator == '/') failed = __builtin_sub_overflow(0, a, &value);
      } else {
        value = operator == '/' ? a / b : a % b;
      }
      break;
    case '_': failed = __builtin_sub_overflow(0, a, &value); break;
    case '&': result->integer = a & b; return NULL;
    case '|': result->integer = a | b; return NULL;
    case '^': result->integer = a ^ b; return NULL;
    case '`': *result = number_wrap((Number){ ~a }, type); return NULL;
    default:
      if ((uint64_t)b >= number_bits(type)) return "Shift out of range";
      if (operator == '{') *result = number_wrap((Number){ (int64_t)((uint64_t)a << b) }, type);
      else result->integer = wide ? (int64_t)((uint64_t)a >> b) : a >> b;
      return NULL;
  }
  if (wide) value = (int64_t)bits;
  if (failed || (!wide && !number_fits(value, 0, type))) return overflow;
  result->integer = value;
  return NULL;
}

int number_compare(unsigned type, unsigned char operator, Number left, Number right) {
  int less, equal;
  if (is_float(type)) {
    less = left.real < right.real;
    equal = left.real == right.real;
    // Every comparison with NaN is false except inequality.
    if (left.real != left.real || right.real != right.real) return operator == '~';
  } else {
    less = type == U64 ? (uint64_t)left.integer < (uint64_t)right.integer : left.integer < right.integer;
    equal = left.integer == right.integer;
  }
  switch (operator) {
    case '=': return equal;
    case '~': return !equal;
    case '<': return less;
    case '[': return less || equal;
    case '>': return !less && !equal;
    default: return !less;
  }
}

int number_convert(Number value, unsigned from, unsigned to, Number *result) {
  if (is_float(to)) {
    double real = is_float(from) ? value.real : to == F32
      ? (from == U64 ? (float)(uint64_t)value.integer : (float)value.integer)
      : (from == U64 ? (double)(uint64_t)value.integer : (double)value.integer);
    result->real = narrow(to, real);
    return 1;
  }
  if (!is_float(from)) {
    *result = value;
    if (to == CHAR) return valid_character(value.integer);
    return number_fits(value.integer, from == U64 && value.integer < 0, to);
  }
  // Both limits are powers of two, so they are exact.
  double whole = trunc(value.real);
  unsigned bits = number_bits(to);
  double limit = ldexp(1, bits - !is_unsigned(to));
  if (!(whole < limit && whole >= (is_unsigned(to) ? 0 : -limit))) return 0;
  result->integer = to == U64 ? (int64_t)(uint64_t)whole : (int64_t)whole;
  return 1;
}

void number_format(Number value, unsigned type, char text[NUMBER_TEXT]) {
  if (type == U64) {
    snprintf(text, NUMBER_TEXT, "%llu", (unsigned long long)value.integer);
    return;
  }
  if (!is_float(type)) {
    snprintf(text, NUMBER_TEXT, "%lld", (long long)value.integer);
    return;
  }
  if (!isfinite(value.real)) {
    strcpy(text, isnan(value.real) ? "NaN" : value.real > 0 ? "inf" : "-inf");
    return;
  }
  // Use the fewest digits that read back as the same number.
  int limit = type == F32 ? 9 : 17;
  for (int digits = type == F32 ? 6 : 15; digits <= limit; digits++) {
    snprintf(text, NUMBER_TEXT, "%.*g", digits, value.real);
    if ((type == F32 ? strtof(text, NULL) : strtod(text, NULL)) == value.real) break;
  }
  char *exponent = strchr(text, 'e');
  if (!exponent) {
    if (!strchr(text, '.')) strcat(text, ".0");
    return;
  }
  // Write e+05 as e5 and e-05 as e-5.
  char *digits = exponent + 1, *end = digits + (*digits == '-');
  digits += *digits == '-' || *digits == '+';
  while (*digits == '0') digits++;
  memmove(end, digits, strlen(digits) + 1);
}

static const char *skip_digits(const char *text) {
  while (isdigit((unsigned char)*text)) text++;
  return text;
}

static int valid_real(const char *text) {
  text += *text == '-';
  const char *end = skip_digits(text);
  if (end == text) return 0;
  if (*end == '.') {
    text = end + 1;
    end = skip_digits(text);
    if (end == text) return 0;
  }
  if (*end == 'e' || *end == 'E') {
    text = end + 1;
    text += *text == '-' || *text == '+';
    end = skip_digits(text);
    if (end == text) return 0;
  }
  return !*end;
}

ParseStatus number_parse(const char *text, unsigned type, Number *result) {
  if (is_float(type)) {
    if (!valid_real(text)) return PARSE_INVALID;
    result->real = type == F32 ? strtof(text, NULL) : strtod(text, NULL);
    return isfinite(result->real) ? PARSED : PARSE_RANGE;
  }
  int negative = *text == '-', large = 0;
  text += negative;
  const char *end = skip_digits(text);
  if (end == text || *end) return PARSE_INVALID;
  uint64_t value = 0;
  for (; *text; text++)
    if (__builtin_mul_overflow(value, 10u, &value) || __builtin_add_overflow(value, (unsigned)(*text - '0'), &value)) large = 1;
  if (large || (negative && value > (uint64_t)INT64_MAX + 1)) return PARSE_RANGE;
  result->integer = (int64_t)(negative ? 0 - value : value);
  return number_fits(result->integer, !negative && value > INT64_MAX, type) ? PARSED : PARSE_RANGE;
}
