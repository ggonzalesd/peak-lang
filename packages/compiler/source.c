#include "internal.h"
#include "lexer.h"
#include <setjmp.h>
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>

typedef struct Chunk {
  struct Chunk *next;
  size_t used, size;
  max_align_t data[];
} Chunk;

static Chunk *chunks;
static Diagnostic *diagnostic;
static jmp_buf abort_compile;

static _Noreturn void report(const char *code, const char *format, va_list args) {
  diagnostic->code = code;
  vsnprintf(diagnostic->message, sizeof diagnostic->message, format, args);
  longjmp(abort_compile, 1);
}

_Noreturn void fail(const char *code, const char *format, ...) {
  va_list args;
  va_start(args, format);
  report(code, format, args);
}

_Noreturn void fail_at(Span span, const char *code, const char *format, ...) {
  diagnostic->span = span;
  va_list args;
  va_start(args, format);
  report(code, format, args);
}

void *allocate(size_t size) {
  size_t unit = sizeof(max_align_t);
  if (size > SIZE_MAX / 2) fail("C902", "Out of memory");
  size = (size + unit - 1) / unit * unit;
  if (!chunks || size > chunks->size - chunks->used) {
    size_t capacity = size > 65536 ? size : 65536;
    Chunk *chunk = calloc(1, sizeof(Chunk) + capacity);
    if (!chunk) fail("C902", "Out of memory");
    *chunk = (Chunk){ .next = chunks, .size = capacity };
    chunks = chunk;
  }
  void *memory = (char *)chunks->data + chunks->used;
  chunks->used += size;
  return memory;
}

void *grow(void *items, size_t count, size_t *capacity, size_t size) {
  if (count < *capacity) return items;
  size_t larger = *capacity ? *capacity * 2 : 8;
  void *copy = allocate(larger * size);
  if (count) memcpy(copy, items, count * size);
  *capacity = larger;
  return copy;
}

int compile_source(FILE *input, const char *path, Program *program, Diagnostic *error) {
  diagnostic = error;
  *error = (Diagnostic){0};
  *program = (Program){0};
  snprintf(error->path, sizeof error->path, "%s", path);
  size_t length;
  char *source = read_source(input, &length);
  if (!source) {
    error->code = "C900";
    strcpy(error->message, "Read error");
    return 0;
  }
  int ok = !setjmp(abort_compile);
  if (ok) generate(check(parse(source, length)), program);
  while (chunks) {
    Chunk *next = chunks->next;
    free(chunks);
    chunks = next;
  }
  free(source);
  return ok;
}
