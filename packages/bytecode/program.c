#include "program.h"
#include <stdlib.h>
#include <string.h>

static const char magic[] = "CAU2";
enum { VERSION = 3 };

unsigned read_long_operand(const unsigned char *code, size_t *pc) {
  unsigned value = 0;
  for (int shift = 0;; shift += 7) {
    unsigned byte = code[(*pc)++];
    value |= (byte & 127) << shift;
    if (byte < 128) return value;
  }
}

const char *load_bytecode(FILE *input, Program *program) {
  release_program(program);
  char header[sizeof magic - 1];
  if (fread(header, 1, sizeof header, input) != sizeof header || memcmp(header, magic, VERSION))
    return "Invalid bytecode header";
  if (header[VERSION] != magic[VERSION]) return "Unsupported bytecode version, compile the source again";
  size_t capacity = 4096;
  program->code = malloc(capacity);
  while (program->code) {
    program->length += fread(program->code + program->length, 1, capacity - program->length, input);
    if (program->length < capacity) return ferror(input) ? "Read error" : NULL;
    unsigned char *larger = realloc(program->code, capacity *= 2);
    if (!larger) break;
    program->code = larger;
  }
  return "Out of memory";
}

const char *save_bytecode(FILE *output, const Program *program) {
  if (fwrite(magic, 1, sizeof magic - 1, output) != sizeof magic - 1 ||
    fwrite(program->code, 1, program->length, output) != program->length)
    return "Write error";
  return NULL;
}

void release_analysis(Program *program) {
  for (size_t i = 0; i < program->type_count; i++) free(program->types[i].members);
  for (size_t i = 0; i < program->function_count; i++) free(program->functions[i].parameters);
  free(program->types);
  free(program->functions);
  free(program->globals);
  free(program->local_sites);
  *program = (Program){ .code = program->code, .length = program->length };
}

void release_program(Program *program) {
  release_analysis(program);
  free(program->code);
  *program = (Program){0};
}
