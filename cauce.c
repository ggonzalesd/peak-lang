#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#include <stdint.h>

enum { LIMIT = 4096 };
static unsigned char code[LIMIT];
static size_t length;
static int32_t stack[LIMIT];
static size_t depth;

static void fail(const char *message) {
    fprintf(stderr, "%s\n", message);
    exit(1);
}

static void emit(unsigned char byte) {
    if (length == LIMIT) fail("Programa demasiado largo");
    code[length++] = byte;
}

static void compile(FILE *source) {
    char word[128];
    while (fscanf(source, "%127s", word) == 1) {
        if (strlen(word) == 127) fail("Palabra demasiado larga");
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
    if (ferror(source)) fail("Error de lectura");
}

static int32_t pop(void) {
    if (!depth) fail("Faltan valores");
    return stack[--depth];
}

static void push(int64_t value) {
    if (value < INT32_MIN || value > INT32_MAX) fail("Desbordamiento");
    if (depth == LIMIT) fail("Pila llena");
    stack[depth++] = value;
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
        } else if (op == '!') {
            printf("%ld\n", (long)pop());
        } else {
            int64_t right = pop();
            int64_t left = pop();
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
        compile(input);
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
