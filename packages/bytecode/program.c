#include "program.h"
#include <stdlib.h>
#include <string.h>

static const char magic[] = "PEK1";
enum { VERSION = 3 };
// The positions go last, followed by their length and this mark.
static const char mark[] = "PEKP";
enum { MARK = sizeof mark - 1, FOOTER = MARK + 4 };

unsigned read_long_operand(const unsigned char *code, size_t *pc) {
  unsigned value = 0;
  for (int shift = 0;; shift += 7) {
    unsigned byte = code[(*pc)++];
    value |= (byte & 127) << shift;
    if (byte < 128) return value;
  }
}

// Move the positions out of the code.
static const char *split_positions(Program *program) {
  if (program->length < FOOTER) return NULL;
  const unsigned char *footer = program->code + program->length - FOOTER;
  if (memcmp(footer + 4, mark, MARK)) return NULL;
  size_t size = 0;
  for (int i = 0; i < 4; i++) size |= (size_t)footer[i] << 8 * i;
  if (size > program->length - FOOTER) return "Invalid position table";
  program->positions = malloc(size + 1);
  if (!program->positions) return "Out of memory";
  program->length -= FOOTER + size;
  program->positions_length = size;
  memcpy(program->positions, program->code + program->length, size);
  return NULL;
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
    if (program->length < capacity) return ferror(input) ? "Read error" : split_positions(program);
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
  if (!program->positions) return NULL;
  size_t size = program->positions_length;
  unsigned char length[4];
  for (int i = 0; i < 4; i++) length[i] = size >> 8 * i;
  if (fwrite(program->positions, 1, size, output) != size || fwrite(length, 1, 4, output) != 4 ||
      fwrite(mark, 1, MARK, output) != MARK)
    return "Write error";
  return NULL;
}

static int read_position(const Program *program, size_t *at, unsigned *value) {
  *value = 0;
  for (int shift = 0; shift < 32 && *at < program->positions_length; shift += 7) {
    unsigned byte = program->positions[(*at)++];
    *value |= (byte & 127) << shift;
    if (byte < 128) return 1;
  }
  return 0;
}

int find_position(const Program *program, size_t offset, SourcePosition *position) {
  size_t at = 0, start = 0;
  unsigned files, length, delta, file, line, column, found = 0;
  if (!read_position(program, &at, &files)) return 0;
  size_t first = at;
  for (unsigned i = 0; i < files; i++) {
    if (!read_position(program, &at, &length) || length > program->positions_length - at) return 0;
    at += length;
  }
  // The last entry at or before the offset belongs to the instruction.
  while (at < program->positions_length) {
    if (!read_position(program, &at, &delta) || !read_position(program, &at, &file) ||
        !read_position(program, &at, &line) || !read_position(program, &at, &column) || file >= files)
      return 0;
    start += delta;
    if (start > offset) break;
    position->line = line;
    position->column = column;
    position->path_length = file;
    found = 1;
  }
  if (!found) return 0;
  file = position->path_length;
  for (at = first; read_position(program, &at, &length) && file; file--) at += length;
  position->path = (const char *)program->positions + at;
  position->path_length = length;
  return 1;
}

void release_analysis(Program *program) {
  for (size_t i = 0; i < program->type_count; i++) free(program->types[i].members);
  for (size_t i = 0; i < program->function_count; i++) free(program->functions[i].parameters);
  free(program->types);
  free(program->functions);
  free(program->globals);
  free(program->natives);
  free(program->local_sites);
  *program = (Program){ .code = program->code, .length = program->length, .positions = program->positions,
                        .positions_length = program->positions_length, .tests = program->tests,
                        .test_count = program->test_count };
}

void release_program(Program *program) {
  release_analysis(program);
  free(program->code);
  free(program->positions);
  for (size_t i = 0; i < program->test_count; i++) {
    free(program->tests[i].name);
    free(program->tests[i].reason);
    free(program->tests[i].stops);
  }
  free(program->tests);
  *program = (Program){0};
}
