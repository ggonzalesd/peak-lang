#include "program.h"
#include <string.h>

// CAU1 solo tiene instrucciones secuenciales. Basta recorrerlas una vez.
const char *verify(const Program *program, size_t *offset) {
    enum Kind { EMPTY, NUMBER, STRING };
    enum Kind stack[LIMIT], slots[SLOTS] = {EMPTY};
    size_t depth = 0, pc = 0;
    const unsigned char *code = program->code;
    size_t length = program->length;
    *offset = 0;
    if (length > LIMIT) return "Programa demasiado largo";
    while (pc < length) {
        *offset = pc;
        unsigned op = code[pc++];
        switch (op) {
            case 'N':
                if (length - pc < 4) return "Número incompleto";
                pc += 4;
                stack[depth++] = NUMBER;
                break;
            case 'S': {
                const unsigned char *end = memchr(code + pc, 0, length - pc);
                if (!end) return "Cadena incompleta";
                pc = (size_t)(end - code) + 1;
                stack[depth++] = STRING;
                break;
            }
            case 'R':
                stack[depth++] = STRING;
                break;
            case 'V':
            case 'L': {
                if (pc == length) return "Variable incompleta";
                unsigned slot = code[pc++];
                if (op == 'V') {
                    if (!depth) return "Faltan valores";
                    slots[slot] = stack[--depth];
                } else {
                    if (!slots[slot]) return "Variable sin inicializar";
                    stack[depth++] = slots[slot];
                }
                break;
            }
            case '!':
            case 'E':
            case 'W':
                if (!depth) return "Faltan valores";
                depth--;
                break;
            case '+':
            case '-':
            case '*':
                if (depth < 2) return "Faltan valores";
                if (stack[depth - 1] != NUMBER || stack[depth - 2] != NUMBER)
                    return "Se requieren enteros";
                depth--;
                break;
            default:
                return "Instrucción desconocida";
        }
    }
    return NULL;
}
