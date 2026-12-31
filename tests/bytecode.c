// Damaged bytecode must be rejected before it runs.
#include "runtime/vm.h"
#include <string.h>

typedef enum { LOAD, VERIFY, RUN } Phase;

#define BYTES(text) text, sizeof(text) - 1

static const struct {
  const char *name;
  const char *bytes;
  size_t length;
  Phase phase;  // Where the error appears.
  size_t offset;
  const char *message;
} cases[] = {
  { "stack underflow", BYTES("CAU2\000\000\000+"), VERIFY, 3, "Stack underflow" },
  { "truncated operand", BYTES("CAU2\000\000\000N"), VERIFY, 3, "Truncated integer" },
  { "verify before printing", BYTES("CAU2\004q\002\002\000Q\002\002\002d\002\040\041d\002\037\041\000\000Swords\000WDL\001"), VERIFY, 28, "Uninitialized variable" },
  { "reject the previous bytecode version", BYTES("CAU1"), LOAD, 0, "Unsupported bytecode version, compile the source again" },
  { "empty test range", BYTES("CAU2\000\000\0003\001\001"), VERIFY, 3, "Invalid test range" },
  { "unknown test event", BYTES("CAU2\000\000\0004\005"), VERIFY, 3, "Invalid test event" },
  { "assert without its texts", BYTES("CAU2\000\000\000Sa\0005"), VERIFY, 6, "Expected string operands" },
  { "test title of another type", BYTES("CAU2\000\000\000T7"), VERIFY, 4, "Expected string operand" },
  { "reject an enum nested in itself without a record", BYTES("CAU2\001Q\001\040\000\000"), VERIFY, 1, "Enum nesting limit exceeded" },
  { "invalid outer loop distance", BYTES("CAU2\000\000\000P\002K\001"), VERIFY, 5, "Invalid loop distance" },
  { "unknown bytecode variant", BYTES("CAU2\001Q\001\000\000\000Z\040\001"), VERIFY, 6, "Unknown enum variant" },
  { "read requires registered enum types", BYTES("CAU2\000\000\000r"), VERIFY, 3, "Invalid input signature" },
  { "reject truncated recovery", BYTES("CAU2\001q\002\001\000\000\000Z\040\001c\000\005"), VERIFY, 10, "Invalid fallback length" },
  { "reject duplicate bytecode match tags", BYTES("CAU2\001Q\002\000\000\000\000Z\040\000j\003\010\000\000\001T\000\000\001B"), VERIFY, 16, "Invalid match variant" },
  { "reject an arm after the one of the rest", BYTES("CAU2\001Q\002\000\000\000\000Z\040\001j\000\007\377\001\000\000\000\000\000"), VERIFY, 10, "Unexpected match data" },
  { "reject a value in the arm of the rest", BYTES("CAU2\001Q\002\000\000\000\000Z\040\001j\000\004\377\001\001\000"), VERIFY, 10, "Invalid payload binding" },
  { "reject a match with values without a last arm", BYTES("CAU2\000\000\000T.\000\001\003\001T\000"), VERIFY, 9, "Missing match arm" },
  { "reject an arm after the last one", BYTES("CAU2\000\000\000T.\000\001\004\000\000\000\000"), VERIFY, 4, "Unexpected match data" },
  { "reject a test that is not a bool", BYTES("CAU2\000\000\000T.\000\001\004\001n\000\000"), VERIFY, 9, "Invalid expression block value" },
  { "reject a match with values without a slot", BYTES("CAU2\000\000\000T.\000\000\002\000\000"), VERIFY, 4, "Invalid match header" },
  { "reject missing field write operands", BYTES("CAU2\000\000\000w"), VERIFY, 3, "Missing field assignment operands" },
  { "reject mismatched field write bytecode", BYTES("CAU2\001R\001\001\000\000N\000F\040\000Tw\000"), VERIFY, 12, "Invalid field assignment" },
  { "reject a literal outside its type", BYTES("CAU2\000\000\000i\007\200\004"), VERIFY, 3, "Integer out of range" },
  { "reject an unknown number type", BYTES("CAU2\000\000\000i\002\000"), VERIFY, 3, "Integer out of range" },
  { "reject a float bit operator", BYTES("CAU2\000\000\000R\014\000\000\000\000\000\000\000\000R\014\000\000\000\000\000\000\000\000x\014&"), VERIFY, 23, "Invalid float operator" },
  { "reject mixed number operands", BYTES("CAU2\000\000\000i\007\000i\010\000x\007+"), VERIFY, 9, "Invalid number operands" },
  { "reject an unchecked narrowing", BYTES("CAU2\000\000\000N\000v\001\007"), VERIFY, 5, "Unsafe conversion" },
  { "reject a conversion without its error type", BYTES("CAU2\000\000\000N\000Y\001\040"), VERIFY, 5, "Invalid conversion signature" },
  { "reject printing a float", BYTES("CAU2\000\000\000R\014\000\000\000\000\000\000\000\000$\001"), VERIFY, 13, "Expected printable value" },
  { "reject an invalid char", BYTES("CAU2\000\000\000i\015\200\340\006"), VERIFY, 3, "Integer out of range" },
  { "reject an unchecked char conversion", BYTES("CAU2\000\000\000N\000v\001\015"), VERIFY, 5, "Invalid conversion" },
  { "reject an unknown text method", BYTES("CAU2\000\000\000Sa\000O\077\001"), VERIFY, 6, "Unknown text method" },
  { "reject a text method without operands", BYTES("CAU2\000\000\000O\000\001"), VERIFY, 3, "Stack underflow" },
  { "reject iterating a number", BYTES("CAU2\000\000\000N\000X\015\000\000"), VERIFY, 5, "Expected text operand" },
  { "reject a list type with two members", BYTES("CAU2\001l\002\001\001\000\000"), VERIFY, 1, "Invalid list type" },
  { "reject an empty array type", BYTES("CAU2\001a\001\001\000\000\000"), VERIFY, 1, "Invalid array length" },
  { "reject the wrong number of array values", BYTES("CAU2\001a\001\001\002\000\000N\000#\040\001"), VERIFY, 9, "Invalid list type" },
  { "reject a list element of another type", BYTES("CAU2\001l\001\001\000\000Sa\000#\040\001"), VERIFY, 9, "Invalid list element" },
  { "reject an unknown list method", BYTES("CAU2\001l\001\001\000\000#\040\000@\077\001\001"), VERIFY, 9, "Unknown list method" },
  { "reject changing the size of an array", BYTES("CAU2\001a\001\001\002\000\000N\000N\000#\040\002N\000@\004\001\037"), VERIFY, 16, "Invalid list method" },
  { "reject a position in a number", BYTES("CAU2\001l\001\001\000\000N\000N\000)"), VERIFY, 10, "Expected list and position" },
  { "reject writing another type in a list", BYTES("CAU2\001l\001\001\000\000#\040\000N\000Sa\000;"), VERIFY, 14, "Invalid list element" },
  { "reject iterating without a list", BYTES("CAU2\001l\001\001\000\000N\000:\000\000"), VERIFY, 8, "Expected list operand" },
  { "bytecode without positions", BYTES("CAU2\000\000\000N\002N\000/D"), RUN, 7, "Division by zero" },
  { "damaged position table", BYTES("CAU2\000\000\000N\002N\000/D\005\001\000\000\000CAUP"), RUN, 7, "Division by zero" },
  { "position table longer than the file", BYTES("CAU2\000\000\000N\002\377\000\000\000CAUP"), LOAD, 0, "Invalid position table" },
  { "reject an unknown native function", BYTES("CAU2\000\000\0000\000\012std/math.x"), VERIFY, 3, "Unknown native function, this file needs another version of Cauce" },
  { "reject a native index out of order", BYTES("CAU2\000\000\000R\014\000\000\000\000\000\000\000\0000\001\015std/math.sqrt"), VERIFY, 13, "Invalid native index" },
  { "reject a native argument of another type", BYTES("CAU2\000\000\000N\0000\000\015std/math.sqrt"), VERIFY, 5, "Invalid argument type" },
  { "reject a native call without arguments", BYTES("CAU2\000\000\0000\000\015std/math.sqrt"), VERIFY, 3, "Stack underflow" },
  { "reject arguments in a repeated position", BYTES("CAU2\000\000\000N\000N\000d\002\000\000"), VERIFY, 7, "Invalid argument order" },
  { "reject an argument that does not exist", BYTES("CAU2\000\000\000N\000N\000d\002\000\002"), VERIFY, 7, "Invalid argument order" },
  { "reject the order of missing arguments", BYTES("CAU2\000\000\000N\000d\002\001\000"), VERIFY, 5, "Invalid argument order" },
  { "reject a hash without operands", BYTES("CAU2\000\000\000N\000q\001"), VERIFY, 5, "Invalid hash operands" },
  { "reject a hash of another type", BYTES("CAU2\000\000\000N\000Tq\001"), VERIFY, 6, "Invalid hash operands" },
  { "reject a hash of a struct type", BYTES("CAU2\000\000\000N\000N\000q\040"), VERIFY, 7, "Invalid hash operands" },
  { "reject a truncated native name", BYTES("CAU2\000\000\0000\000\077std"), VERIFY, 3, "Missing native function" },
  { "reject a value of an unknown function", BYTES("CAU2\001c\002\001\001\001\001\001\001\003L\000U\000z\040\001"), VERIFY, 14, "Invalid function value" },
  { "reject a function value of another type", BYTES("CAU2\001c\002\001\001\001\001\001\003\002TU\000z\040\000"), VERIFY, 13, "Invalid function value" },
  { "reject a function argument of another type", BYTES("CAU2\001c\002\001\001\001\001\001\001\003L\000U\000z\040\000Tk\001"), VERIFY, 18, "Invalid argument type" },
  { "reject a function without its captured values", BYTES("CAU2\002c\002\001\001R\001\001\001\002\041\001\001\003L\001U\000z\040\000"), VERIFY, 18, "Missing captured values" },
  { "reject other captured values", BYTES("CAU2\002c\002\001\001R\001\001\001\002\041\001\001\003L\001U\000N\000z\040\000"), VERIFY, 20, "Invalid captured values" },
};

int main(void) {
  size_t count = sizeof cases / sizeof *cases, failures = 0;
  for (size_t i = 0; i < count; i++) {
    FILE *file = tmpfile();
    if (!file || fwrite(cases[i].bytes, 1, cases[i].length, file) != cases[i].length) {
      perror("Cannot write a temporary file");
      return 1;
    }
    rewind(file);
    Program program = {0};
    Trace trace;
    Phase phase = LOAD;
    size_t offset = 0;
    const char *message = load_bytecode(file, &program);
    fclose(file);
    if (!message) {
      phase = VERIFY;
      message = verify(&program, &offset);
    }
    if (!message) {
      phase = RUN;
      message = run(&program, &trace);
      offset = trace.offset;
    }
    if (!message || phase != cases[i].phase || offset != cases[i].offset || strcmp(message, cases[i].message)) {
      fprintf(stderr, "%s: got \"%s\" at byte %zu\n", cases[i].name, message ? message : "no error", offset);
      failures++;
    }
    release_program(&program);
  }
  printf("%zu bytecode cases, %zu failed\n", count, failures);
  return failures != 0;
}
