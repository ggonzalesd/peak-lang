#include "program.h"
#include <string.h>

// CAU1 has straight-line code, so one pass is sufficient.
const char *verify(const Program *program, size_t *offset) {
    enum Kind { EMPTY, NUMBER, STRING };
    enum Kind stack[LIMIT], slots[SLOTS] = {EMPTY};
    size_t depth = 0, pc = 0;
    const unsigned char *code = program->code;
    size_t length = program->length;
    *offset = 0;
    if (length > LIMIT) return "Program too large";
    while (pc < length) {
        *offset = pc;
        unsigned op = code[pc++];
        switch (op) {
            case 'N':
                if (length - pc < 4) return "Truncated integer";
                pc += 4;
                stack[depth++] = NUMBER;
                break;
            case 'S': {
                const unsigned char *end = memchr(code + pc, 0, length - pc);
                if (!end) return "Unterminated string";
                pc = (size_t)(end - code) + 1;
                stack[depth++] = STRING;
                break;
            }
            case 'R':
                stack[depth++] = STRING;
                break;
            case 'V':
            case 'L': {
                if (pc == length) return "Missing variable slot";
                unsigned slot = code[pc++];
                if (op == 'V') {
                    if (!depth) return "Stack underflow";
                    slots[slot] = stack[--depth];
                } else {
                    if (!slots[slot]) return "Uninitialized variable";
                    stack[depth++] = slots[slot];
                }
                break;
            }
            case '!':
            case 'E':
            case 'W':
                if (!depth) return "Stack underflow";
                depth--;
                break;
            case '+':
            case '-':
            case '*':
                if (depth < 2) return "Stack underflow";
                if (stack[depth - 1] != NUMBER || stack[depth - 2] != NUMBER)
                    return "Expected integer operands";
                depth--;
                break;
            default:
                return "Unknown instruction";
        }
    }
    return NULL;
}
