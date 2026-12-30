#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#include <stdint.h>

enum { LIMIT = 4096 };
static unsigned char code[LIMIT];
static size_t length;
typedef struct {
    int32_t number;
    const char *text;
} Value;

static Value stack[LIMIT];
static Value variables[256];
static char input_text[LIMIT];
static size_t used;
static size_t depth;

static void fail(const char *message) {
    fprintf(stderr, "%s\n", message);
    exit(1);
}

static void emit(unsigned char byte) {
    if (length == LIMIT) fail("Programa demasiado largo");
    code[length++] = byte;
}

typedef struct {
    char name[128];
    size_t start, end;
    unsigned char body[LIMIT];
} Word;

static Word words[256];
static size_t count;

static Word *lookup(const char *name) {
    for (size_t i = 0; i < count; i++)
        if (!strcmp(words[i].name, name)) return &words[i];
    return NULL;
}

static void compile(FILE *source, const char *path, unsigned level) {
    if (level > 16) fail("Demasiados módulos anidados");
    Word *definition = NULL;
    char word[128];
    while (fscanf(source, "%127s", word) == 1) {
        if (strlen(word) == 127) fail("Palabra demasiado larga");
        if (word[0] == '@') {
            if (definition || !word[1]) fail("Importación inválida");
            const char *slash = strrchr(path, '/');
            int prefix = slash ? (int)(slash - path + 1) : 0;
            char file[4096];
            if (snprintf(file, sizeof file, "%.*s%s", prefix, path, word + 1)
                >= (int)sizeof file) fail("Ruta demasiado larga");
            FILE *module = fopen(file, "r");
            if (!module) fail("Módulo inaccesible");
            compile(module, file, level + 1);
            fclose(module);
            continue;
        }
        if (word[0] == ':') {
            if (definition || !word[1] || lookup(word + 1) ||
                count == sizeof words / sizeof *words)
                fail("Definición inválida o repetida");
            if (strspn(word + 1, "abcdefghijklmnopqrstuvwxyz_") != strlen(word + 1))
                fail("Nombre inválido");
            definition = &words[count];
            strcpy(definition->name, word + 1);
            definition->start = length;
            continue;
        }
        if (!strcmp(word, ";")) {
            if (!definition) fail("Cierre inesperado");
            definition->end = length;
            memcpy(definition->body, code + definition->start,
                   length - definition->start);
            length = definition->start;
            count++;
            definition = NULL;
            continue;
        }
        Word *known = lookup(word);
        if (known) {
            for (size_t i = known->start; i < known->end; i++) emit(known->body[i - known->start]);
            continue;
        }
        if (strlen(word) == 1 && strchr("+-*!", word[0])) {
            emit(word[0]);
            continue;
        }
        char *end;
        errno = 0;
        long number = strtol(word, &end, 10);
        if (*end || errno || number < INT32_MIN || number > INT32_MAX) {
            fprintf(stderr, "Entrada inválida: %s\n", word);
            exit(1);
        }
        emit('N');
        for (int shift = 0; shift < 32; shift += 8)
            emit((uint32_t)number >> shift);
    }
    if (definition) fail("Falta cerrar la definición");
    if (ferror(source)) fail("Error de lectura");
}

#include "script.h"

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

static void run(void) {
    size_t pc = 0;
    while (pc < length) {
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
}

int main(int argc, char **argv) {
    if (argc != 2 && !(argc == 4 && !strcmp(argv[2], "-o")))
        fail("Uso: cauce fuente [-o salida] | cauce archivo.cb");
    FILE *input = fopen(argv[1], "rb");
    if (!input) fail("No se pudo abrir la entrada");
    const char *suffix = strrchr(argv[1], '.');
    if (suffix && !strcmp(suffix, ".cb")) {
        if (argc != 2) fail("Se esperaba código fuente");
        char header[4];
        if (fread(header, 1, 4, input) != 4 || memcmp(header, "CAU1", 4))
            fail("Cabecera incorrecta");
        int byte;
        while ((byte = fgetc(input)) != EOF) emit(byte);
        if (ferror(input)) fail("Error de lectura");
    } else {
        int initial;
        do initial = fgetc(input); while (isspace(initial));
        if (initial != EOF) ungetc(initial, input);
        char first[8] = {0};
        if (fscanf(input, "%7[a-z]", first) == EOF && ferror(input))
            fail("Error de lectura");
        if (fseek(input, 0, SEEK_SET)) fail("Se requiere un archivo de fuente");
        if (!strcmp(first, "import") || !strcmp(first, "let")) compile_script(input);
        else compile(input, argv[1], 0);
    }
    fclose(input);
    if (argc == 2) run();
    else {
        FILE *output = fopen(argv[3], "wb");
        if (!output || fwrite("CAU1", 1, 4, output) != 4 ||
            fwrite(code, 1, length, output) != length || fclose(output))
            fail("Error de escritura");
    }
}
