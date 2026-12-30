#include "internal.h"
#include <setjmp.h>
#include <string.h>
#include <stdarg.h>

static Program *target;
static Diagnostic *diagnostic;
static jmp_buf abort_compile;

void locate(Span span) {
  diagnostic->span = span;
}

_Noreturn void fail(const char *code, const char *format, ...) {
  diagnostic->code = code;
  va_list args;
  va_start(args, format);
  vsnprintf(diagnostic->message, sizeof diagnostic->message, format, args);
  va_end(args);
  longjmp(abort_compile, 1);
}

size_t position(void) {
  return target->length;
}

void patch_byte(size_t field, unsigned char value) {
  target->code[field] = value;
}

void patch_length(size_t field, size_t start) {
  size_t length = position() - start;
  target->code[field] = length;
  target->code[field + 1] = length >> 8;
}

void prepend(const unsigned char *bytes, size_t count) {
  if (count > LIMIT - position()) fail("C901", "Program too large");
  memmove(target->code + count, target->code, position());
  memcpy(target->code, bytes, count);
  target->length += count;
}

void emit(unsigned char byte) {
  if (target->length == LIMIT) fail("C901", "Program too large");
  target->code[target->length++] = byte;
}

int compile_source(FILE *input, const char *path, Program *program, Diagnostic *error) {
  target = program;
  target->length = 0;
  diagnostic = error;
  *error = (Diagnostic){0};
  snprintf(error->path, sizeof error->path, "%s", path);
  if (setjmp(abort_compile)) return 0;
  compile_script(input);
  return 1;
}
