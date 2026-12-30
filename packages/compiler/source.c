#include "internal.h"
#include <setjmp.h>
#include <string.h>
#include <ctype.h>
#include <errno.h>
#include <stdlib.h>

typedef struct {
    char name[128];
    size_t start, end;
    unsigned char body[LIMIT];
} Word;

static Word words[256];
static Program *target;
static Diagnostic *diagnostic;
static jmp_buf abort_compile;
static FILE *modules[16];
static unsigned opened;

_Noreturn void fail(const char *message) {
    snprintf(diagnostic->message, sizeof diagnostic->message, "%s", message);
    longjmp(abort_compile, 1);
}

void emit(unsigned char byte) {
    if (target->length == LIMIT) fail("Programa demasiado largo");
    target->code[target->length++] = byte;
}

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
            if (opened == 16) fail("Demasiados módulos anidados");
            FILE *module = fopen(file, "r");
            if (!module) fail("Módulo inaccesible");
            modules[opened++] = module;
            compile(module, file, level + 1);
            fclose(modules[--opened]);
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
            definition->start = target->length;
            continue;
        }
        if (!strcmp(word, ";")) {
            if (!definition) fail("Cierre inesperado");
            definition->end = target->length;
            memcpy(definition->body, target->code + definition->start,
                   target->length - definition->start);
            target->length = definition->start;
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
            fail("Entrada inválida");
        }
        emit('N');
        for (int shift = 0; shift < 32; shift += 8)
            emit((uint32_t)number >> shift);
    }
    if (definition) fail("Falta cerrar la definición");
    if (ferror(source)) fail("Error de lectura");
}

int compile_source(FILE *input, const char *path, Program *program, Diagnostic *error) {
    target = program;
    target->length = 0;
    diagnostic = error;
    *error = (Diagnostic){0};
    count = 0;
    if (setjmp(abort_compile)) {
        while (opened) fclose(modules[--opened]);
        return 0;
    }

    int initial;
    do initial = fgetc(input); while (isspace(initial));
    if (initial != EOF) ungetc(initial, input);
    char first[8] = {0};
    if (fscanf(input, "%7[a-z]", first) == EOF && ferror(input))
        fail("Error de lectura");
    if (fseek(input, 0, SEEK_SET)) fail("Se requiere un archivo de fuente");
    if (!strcmp(first, "from") || !strcmp(first, "let")) compile_script(input, error);
    else compile(input, path, 0);
    return 1;
}
