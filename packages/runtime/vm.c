#include "vm.h"
#include <setjmp.h>
#include <string.h>

typedef struct {
    int32_t number;
    const char *text;
} Value;

static Value stack[LIMIT];
static Value variables[SLOTS];
static char input_text[LIMIT];
static size_t used;
static size_t depth;

static jmp_buf abort_run;
static const char *failure;

static _Noreturn void fail(const char *message) {
    failure = message;
    longjmp(abort_run, 1);
}

static Value read_line(void) {
    size_t start = used;
    int c;
    while ((c = getchar()) != EOF && c != '\n') {
        if (!c || used >= LIMIT - 1) fail("Entrada inválida o demasiado larga");
        input_text[used++] = c;
    }
    if (ferror(stdin)) fail("Error de entrada");
    if (c == EOF && used == start) fail("Fin de entrada al exigir Some");
    if (c == '\n' && used > start && input_text[used - 1] == '\r') used--;
    if (used == LIMIT) fail("Entrada demasiado larga");
    input_text[used++] = 0;
    return (Value){ .text = input_text + start };
}

static Value pop(void) {
    if (!depth) fail("Faltan valores");
    return stack[--depth];
}

static void push_value(Value value) {
    if (depth == LIMIT) fail("Pila llena");
    stack[depth++] = value;
}

static void push(int64_t value) {
    if (value < INT32_MIN || value > INT32_MAX) fail("Desbordamiento");
    push_value((Value){ .number = value });
}

const char *run(const Program *program, size_t *offset) {
    if (setjmp(abort_run)) return failure;
    depth = used = 0;
    memset(variables, 0, sizeof variables);
    const unsigned char *code = program->code;
    size_t length = program->length;
    size_t pc = 0;
    while (pc < length) {
        *offset = pc;
        unsigned char op = code[pc++];
        if (op == 'N') {
            if (length - pc < 4) fail("Número incompleto");
            int64_t value = 0;
            for (int shift = 0; shift < 32; shift += 8)
                value |= (int64_t)code[pc++] << shift;
            if (value > INT32_MAX) value -= 1LL << 32;
            push(value);
        } else if (op == 'S') {
            const unsigned char *end = memchr(code + pc, 0, length - pc);
            if (!end) fail("Cadena incompleta");
            push_value((Value){ .text = (const char *)code + pc });
            pc = (size_t)(end - code) + 1;
        } else if (op == 'R') {
            push_value(read_line());
        } else if (op == 'V' || op == 'L') {
            if (pc == length) fail("Variable incompleta");
            unsigned slot = code[pc++];
            if (op == 'V') variables[slot] = pop();
            else push_value(variables[slot]);
        } else if (op == '!' || op == 'W' || op == 'E') {
            FILE *out = op == 'E' ? stderr : stdout;
            Value value = pop();
            int result = value.text ? fprintf(out, "%s\n", value.text)
                                    : fprintf(out, "%ld\n", (long)value.number);
            if (result < 0 || fflush(out)) fail("Error de salida");
        } else {
            Value rhs = pop();
            Value lhs = pop();
            if (rhs.text || lhs.text) fail("Se requieren enteros");
            int64_t right = rhs.number;
            int64_t left = lhs.number;
            switch (op) {
                case '+': push(left + right); break;
                case '-': push(left - right); break;
                case '*': push(left * right); break;
                default: fail("Instrucción desconocida");
            }
        }
    }
    return NULL;
}
