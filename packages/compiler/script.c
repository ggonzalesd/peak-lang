#include "internal.h"
#include <string.h>
#include <stdlib.h>
// The script parser shares the bytecode emitter with the stack compiler.
#include <ctype.h>

typedef enum { INTEGER, TEXT } Type;
typedef struct {
    char name[128];
    Type type;
} Local;

static Local locals[SLOTS];
static size_t local_count;
static int current;
static unsigned line;
static FILE *script;
static Diagnostic *diagnostic;
static int input_enabled, output_enabled, error_enabled, console_enabled;

static _Noreturn void syntax(const char *message) {
    diagnostic->line = line;
    fail(message);
}

static void advance(void) {
    if (current == '\n') line++;
    current = fgetc(script);
    if (current == EOF && ferror(script)) fail("Read error");
}

static void spaces(void) {
    while (isspace(current)) advance();
}

static int take(int c) {
    spaces();
    if (current != c) return 0;
    advance();
    return 1;
}

static void expect(int c) {
    if (!take(c)) {
        char message[64];
        snprintf(message, sizeof message, "expected '%c'", c);
        syntax(message);
    }
}

static void identifier(char name[128]) {
    spaces();
    if (!isalpha(current) && current != '_') syntax("Expected an identifier");
    size_t n = 0;
    while (isalnum(current) || current == '_') {
        if (n == 127) syntax("Identifier too long");
        name[n++] = current;
        advance();
    }
    name[n] = 0;
}

static void keyword(const char *expected) {
    char name[128];
    identifier(name);
    if (strcmp(name, expected)) syntax("Unexpected keyword");
}

static void imports(void) {
    expect('"');
    char module[32];
    size_t n = 0;
    while (current != '"') {
        if (current == EOF || current == 0 || current == '\n' || n == sizeof module - 1)
            syntax("Invalid module path");
        module[n++] = current;
        advance();
    }
    module[n] = 0;
    advance();
    keyword("import");
    expect('{');
    do {
        char name[128];
        identifier(name);
        int *enabled = NULL;
        if (!strcmp(name, "stdin")) enabled = &input_enabled;
        if (!strcmp(name, "stdout")) enabled = &output_enabled;
        if (!strcmp(name, "stderr")) enabled = &error_enabled;
        if (!strcmp(name, "console")) enabled = &console_enabled;
        if (!enabled || *enabled) syntax("Unknown or duplicate import");
        const char *path = enabled == &console_enabled ? "std/console" : "std/io";
        if (strcmp(module, path)) syntax("Symbol belongs to a different module");
        *enabled = 1;
    } while (take(','));
    expect('}');
    expect(';');
}

static Type expression(unsigned precedence, unsigned nesting);

static Type primary(unsigned nesting) {
    if (take('(')) {
        Type type = expression(0, nesting + 1);
        expect(')');
        return type;
    }
    if (take('"')) {
        emit('S');
        while (current != '"') {
            if (current == EOF || current == '\n' || current == 0 || current == '\\')
                syntax("Invalid string or unsupported escape");
            emit(current);
            advance();
        }
        advance();
        emit(0);
        return TEXT;
    }
    if (isdigit(current)) {
        int64_t number = 0;
        do {
            number = number * 10 + current - '0';
            if (number > INT32_MAX) syntax("Integer out of range");
            advance();
        } while (isdigit(current));
        emit('N');
        for (int shift = 0; shift < 32; shift += 8) emit(number >> shift);
        return INTEGER;
    }
    char name[128];
    identifier(name);
    if (input_enabled && !strcmp(name, "stdin")) {
        expect('.');
        keyword("readLine");
        expect('(');
        expect(')');
        expect('.');
        keyword("await");
        expect('!');
        expect('!');
        emit('R');
        return TEXT;
    }
    for (size_t i = 0; i < local_count; i++) {
        if (!strcmp(name, locals[i].name)) {
            emit('L');
            emit(i);
            return locals[i].type;
        }
    }
    syntax("Unknown variable");
    return INTEGER;
}

static Type expression(unsigned precedence, unsigned nesting) {
    if (nesting > 128) syntax("Expression nesting limit exceeded");
    Type type = primary(nesting);
    for (;;) {
        spaces();
        int op = current;
        unsigned rank = op == '*' ? 2 : (op == '+' || op == '-') ? 1 : 0;
        if (rank <= precedence) return type;
        advance();
        if (type != INTEGER || expression(rank, nesting + 1) != INTEGER)
            syntax("Expected integer operands");
        emit(op);
    }
}

static void declaration(void) {
    if (local_count == SLOTS) syntax("Too many variables");
    Local *local = &locals[local_count];
    identifier(local->name);
    for (size_t i = 0; i < local_count; i++)
        if (!strcmp(local->name, locals[i].name)) syntax("Duplicate variable");
    expect('=');
    local->type = expression(0, 0);
    emit('V');
    emit(local_count++);
}

static void output(const char *name) {
    int log = console_enabled && !strcmp(name, "console");
    int err = error_enabled && !strcmp(name, "stderr");
    if (!log && !err && !(output_enabled && !strcmp(name, "stdout")))
        syntax("Unknown output target");
    expect('.');
    keyword(log ? "log" : "writeLine");
    expect('(');
    Type type = expression(0, 0);
    if (!log && type != TEXT) syntax("writeLine expects a string");
    expect(')');
    expect('!');
    emit(err ? 'E' : 'W');
}

void compile_script(FILE *source, Diagnostic *error) {
    diagnostic = error;
    local_count = 0;
    input_enabled = output_enabled = error_enabled = console_enabled = 0;
    script = source;
    line = 1;
    current = 0;
    advance();
    spaces();
    while (current != EOF) {
        char name[128];
        identifier(name);
        if (!strcmp(name, "from")) {
            imports();
        } else {
            if (!strcmp(name, "let")) declaration();
            else output(name);
            expect(';');
        }
        spaces();
    }
}
