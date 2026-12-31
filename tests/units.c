// Direct checks of the lexer, the number operations and the text helpers.
#include "bytecode/number.h"
#include "bytecode/text.h"
#include "compiler/lexer.h"
#include <math.h>
#include <string.h>

static unsigned checks, failures;

#define CHECK(condition) check(condition, #condition, __LINE__)

static void check(int ok, const char *condition, int line) {
  checks++;
  if (ok) return;
  // An exhaustive loop could repeat the same failure thousands of times.
  if (++failures <= 20) fprintf(stderr, "tests/units.c:%d: %s\n", line, condition);
}

static void same_tokens(const char *source, const int *kinds, size_t count, int line) {
  Lexer lexer;
  Token token;
  start_lexer(&lexer, source, strlen(source));
  size_t i = 0;
  for (next_token(&lexer, &token); token.kind != EOF && !token.error_code; next_token(&lexer, &token), i++)
    check(i < count && token.kind == kinds[i], source, line);
  check(!token.error_code && i == count, source, line);
}

#define TOKENS(source, ...) \
  same_tokens(source, (const int[]){ __VA_ARGS__ }, sizeof((const int[]){ __VA_ARGS__ }) / sizeof(int), __LINE__)

static Token first_token(const char *source) {
  Lexer lexer;
  Token token;
  start_lexer(&lexer, source, strlen(source));
  next_token(&lexer, &token);
  return token;
}

static void lexer_tokens(void) {
  TOKENS("let x = 1;", IDENTIFIER, IDENTIFIER, '=', INTEGER_LITERAL, ';');
  TOKENS("a..b ..= 2.5", IDENTIFIER, RANGE, IDENTIFIER, RANGE_INCLUSIVE, FLOAT_LITERAL);
  TOKENS("1..2", INTEGER_LITERAL, RANGE, INTEGER_LITERAL);
  TOKENS("a << b <<= c", IDENTIFIER, SHIFT_LEFT, IDENTIFIER, SHIFT_LEFT_ASSIGN, IDENTIFIER);
  TOKENS("a >> b", IDENTIFIER, '>', '>', IDENTIFIER);
  TOKENS("== != <= >= -> => && ||", EQUAL, DIFFERENT, LESS_EQUAL, GREATER_EQUAL, ARROW, FAT_ARROW, AND, OR);
  TOKENS("+= -= *= /= %= &= |= ^=", ADD_ASSIGN, SUBTRACT_ASSIGN, MULTIPLY_ASSIGN, DIVIDE_ASSIGN, REMAINDER_ASSIGN,
         AND_ASSIGN, OR_ASSIGN, XOR_ASSIGN);
  TOKENS("'a' 'step: \"{\"b\"}\"", CHARACTER_LITERAL, LABEL, ':', STRING_LITERAL);
  TOKENS("a // b\n// c\nd", IDENTIFIER, IDENTIFIER);

  CHECK(first_token("0xFF").number == 255);
  CHECK(first_token("0b1010").number == 10);
  CHECK(first_token("0o17").number == 15);
  CHECK(first_token("1_000").number == 1000);
  CHECK(first_token("18446744073709551615").number == UINT64_MAX);
  CHECK(first_token("1.5e3").real == 1500);
  CHECK(first_token("'\\u{1F600}'").number == 0x1F600);

  const char *const invalid[][2] = {
    { "18446744073709551616", "C003" }, { "1__0", "C003" }, { "0x", "C003" }, { "\"open", "C004" },
    { "\"\\q\"", "C005" }, { "'\\u{D800}'", "C005" }, { "#", "C006" }, { "' '", NULL },
  };
  for (size_t i = 0; i < sizeof invalid / sizeof *invalid; i++) {
    const char *code = first_token(invalid[i][0]).error_code;
    check(code && invalid[i][1] ? !strcmp(code, invalid[i][1]) : code == invalid[i][1], invalid[i][0], __LINE__);
  }

  Lexer lexer;
  Token token;
  const char source[] = "ñ = 1;\r\n  end";
  start_lexer(&lexer, "a\r\n  end", 8);
  next_token(&lexer, &token);
  next_token(&lexer, &token);
  CHECK(token.span.line == 2 && token.span.column == 3 && token.span.offset == 5 && token.span.length == 3);
  start_lexer(&lexer, source, sizeof source - 1);
  next_token(&lexer, &token);
  CHECK(token.error_code != NULL);
}

static int64_t exact(unsigned char operator, int64_t a, int64_t b) {
  switch (operator) {
    case '+': return a + b;
    case '-': return a - b;
    case '*': return a * b;
    case '/': return a / b;
    default: return a % b;
  }
}

// Compares every pair of 8-bit values with the same operation in 64 bits.
static void small_integers(void) {
  static const unsigned types[] = { I8, U8 };
  for (size_t t = 0; t < 2; t++) {
    unsigned type = types[t];
    int64_t low = number_minimum(type), high = number_maximum(type);
    for (int64_t a = low; a <= high; a++) {
      for (int64_t b = low; b <= high; b++) {
        Number left = { .integer = a }, right = { .integer = b }, result;
        for (const char *operator = "+-*/%"; *operator; operator++) {
          const char *error = number_operate(type, *operator, left, right, &result);
          if (strchr("/%", *operator) && !b) {
            CHECK(error != NULL);
            continue;
          }
          int64_t expected = exact(*operator, a, b);
          // The minimum has no positive counterpart, so its remainder by -1 can also stop.
          if (*operator == '%' && a == low && b == -1) continue;
          CHECK((error == NULL) == (expected >= low && expected <= high));
          if (!error) CHECK(result.integer == expected);
        }
        CHECK(number_compare(type, '<', left, right) == (a < b));
        CHECK(number_compare(type, ']', left, right) == (a >= b));
      }
    }
  }
}

static void conversions(void) {
  static const unsigned types[] = { I8, I16, I32, INTEGER, U8, U16, U32, U64 };
  for (size_t i = 0; i < sizeof types / sizeof *types; i++) {
    unsigned type = types[i];
    char text[NUMBER_TEXT];
    const int64_t limits[] = { number_minimum(type), number_maximum(type), 0, 1 };
    for (size_t j = 0; j < 4; j++) {
      Number value = { .integer = limits[j] }, parsed;
      number_format(value, type, text);
      CHECK(number_parse(text, type, &parsed) == PARSED && parsed.integer == value.integer);
      CHECK(number_wrap(value, type).integer == value.integer);
    }
    CHECK(number_type(number_name(type)) == type);
    CHECK(number_widens(type, type));
    Number ignored;
    CHECK(number_parse("99999999999999999999", type, &ignored) == PARSE_RANGE);
    for (const char *const *bad = (const char *const[]){ "", "-", "1x", " 1", "1.5", NULL }; *bad; bad++)
      CHECK(number_parse(*bad, type, &ignored) == PARSE_INVALID);
  }
  CHECK(number_widens(U8, I16) && !number_widens(I8, U64) && !number_widens(U64, INTEGER));
  CHECK(number_wrap((Number){ .integer = 300 }, U8).integer == 44);
  CHECK(number_wrap((Number){ .integer = 200 }, I8).integer == -56);
}

static void reals(void) {
  static const double values[] = { 0.1, 1.0 / 3, 1e21, 1.5e-7, 1.7976931348623157e308, 5e-324, 123456789.125, -2.5 };
  char text[NUMBER_TEXT];
  for (size_t i = 0; i < sizeof values / sizeof *values; i++) {
    Number parsed;
    number_format((Number){ .real = values[i] }, F64, text);
    CHECK(number_parse(text, F64, &parsed) == PARSED && parsed.real == values[i]);
  }
  number_format((Number){ .real = NAN }, F64, text);
  CHECK(!strcmp(text, "NaN"));
  number_format((Number){ .real = 3 }, F64, text);
  CHECK(!strcmp(text, "3.0"));
  number_format((Number){ .real = 0.1f }, F32, text);
  CHECK(!strcmp(text, "0.1"));
  Number result;
  CHECK(!number_convert((Number){ .real = 1e30 }, F64, INTEGER, &result));
  CHECK(!number_convert((Number){ .real = NAN }, F64, INTEGER, &result));
  CHECK(number_convert((Number){ .real = -3.99 }, F64, INTEGER, &result) && result.integer == -3);
}

static void characters(void) {
  for (unsigned point = 1; point <= 0x10FFFF; point++) {
    if (!valid_character(point)) continue;
    char text[CHARACTER_BYTES] = "";
    unsigned decoded;
    size_t size = encode_character(point, text);
    if (decode_character(text, &decoded) != size || decoded != point) CHECK(!"encode and decode a character");
    unsigned upper = change_case(point, 1);
    char changed[CHARACTER_BYTES];
    if (encode_character(upper, changed) != size) CHECK(!"keep the size when changing case");
  }
  CHECK(!valid_character(0) && !valid_character(0xD800) && !valid_character(0x110000) && !valid_character(-1));
  CHECK(change_case(0xF1, 1) == 0xD1 && change_case(0xD1, 0) == 0xF1);
  unsigned point;
  CHECK(decode_character("\xFF", &point) == 1 && point == 0xFFFD);
}

int main(void) {
  lexer_tokens();
  small_integers();
  conversions();
  reals();
  characters();
  printf("%u unit checks, %u failed\n", checks, failures);
  return failures != 0;
}
