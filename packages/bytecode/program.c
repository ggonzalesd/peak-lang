#include "program.h"
#include <string.h>

static const char magic[] = "CAU1";

const char *load_bytecode(FILE *input, Program *program) {
    char header[sizeof magic - 1];
    if (fread(header, 1, sizeof header, input) != sizeof header ||
        memcmp(header, magic, sizeof header)) return "Invalid bytecode header";
    program->length = fread(program->code, 1, LIMIT, input);
    if (fgetc(input) != EOF) return "Program too large";
    return ferror(input) ? "Read error" : NULL;
}

const char *save_bytecode(FILE *output, const Program *program) {
    if (fwrite(magic, 1, sizeof magic - 1, output) != sizeof magic - 1 ||
        fwrite(program->code, 1, program->length, output) != program->length)
        return "Write error";
    return NULL;
}
