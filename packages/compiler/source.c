#include "internal.h"
#include <setjmp.h>
#include <stdarg.h>
#include "lexer.h"
#include <string.h>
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

void locate(Span span) {
    diagnostic->span = span;
}

static void set_path(const char *path) {
    snprintf(diagnostic->path, sizeof diagnostic->path, "%s", path);
}

_Noreturn void fail(const char *code, const char *format, ...) {
    diagnostic->code = code;
    va_list args;
    va_start(args, format);
    vsnprintf(diagnostic->message, sizeof diagnostic->message, format, args);
    va_end(args);
    longjmp(abort_compile, 1);
}

void emit(unsigned char byte) {
    if (target->length == LIMIT) fail("C901", "Program too large");
    target->code[target->length++] = byte;
}

static size_t count;

static Word *lookup(const char *name) {
    for (size_t i = 0; i < count; i++)
        if (!strcmp(words[i].name, name)) return &words[i];
    return NULL;
}

static void compile(FILE *source, const char *path, unsigned level) {
    if (level > 16) fail("C302", "Module nesting limit exceeded");
    Word *definition = NULL;
    Lexer lexer;
    Token token;
    start_lexer(&lexer, source);
    for (;;) {
        next_word(&lexer, &token);
        locate(token.span);
        if (token.error_code) fail(token.error_code, "%s", token.message);
        if (token.kind == EOF) break;
        const char *word = token.text;
        if (word[0] == '@') {
            if (definition || !word[1]) fail("C303", "Invalid import");
            const char *slash = strrchr(path, '/');
            int prefix = slash ? (int)(slash - path + 1) : 0;
            char file[4096];
            if (snprintf(file, sizeof file, "%.*s%s", prefix, path, word + 1)
                >= (int)sizeof file) fail("C304", "Path too long");
            if (opened == 16) fail("C302", "Module nesting limit exceeded");
            FILE *module = fopen(file, "r");
            if (!module) fail("C305", "Cannot open module");
            modules[opened++] = module;
            set_path(file);
            compile(module, file, level + 1);
            set_path(path);
            fclose(modules[--opened]);
            continue;
        }
        if (word[0] == ':') {
            if (definition || !word[1] || lookup(word + 1) ||
                count == sizeof words / sizeof *words)
                fail("C306", "Invalid or duplicate definition");
            if (strspn(word + 1, "abcdefghijklmnopqrstuvwxyz_") != strlen(word + 1))
                fail("C307", "Invalid name");
            definition = &words[count];
            strcpy(definition->name, word + 1);
            definition->start = target->length;
            continue;
        }
        if (!strcmp(word, ";")) {
            if (!definition) fail("C308", "Unexpected end of definition");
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
            fail("C309", "Invalid input");
        }
        emit('N');
        for (int shift = 0; shift < 32; shift += 8)
            emit((uint32_t)number >> shift);
    }
    if (definition) fail("C310", "Unterminated definition");
    if (ferror(source)) fail("C900", "Read error");
}

int compile_source(FILE *input, const char *path, Program *program, Diagnostic *error) {
    target = program;
    target->length = 0;
    diagnostic = error;
    *error = (Diagnostic){0};
    set_path(path);
    count = 0;
    if (setjmp(abort_compile)) {
        while (opened) fclose(modules[--opened]);
        return 0;
    }

    Lexer lexer;
    Token first;
    start_lexer(&lexer, input);
    next_token(&lexer, &first);
    if (ferror(input)) fail("C900", "Read error");
    if (fseek(input, 0, SEEK_SET)) fail("C902", "Expected a seekable source file");
    if (first.kind == IDENTIFIER && !first.error_code &&
        (!strcmp(first.text, "from") || !strcmp(first.text, "let")))
        compile_script(input);
    else compile(input, path, 0);
    return 1;
}
