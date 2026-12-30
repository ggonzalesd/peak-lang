#include "internal.h"
#include "lexer.h"
#include <string.h>

typedef enum { INTEGER, TEXT } Type;
typedef struct {
    char name[128];
    Type type;
} Local;

static Local locals[SLOTS];
static size_t local_count;
static Lexer lexer;
static Token current;
static int input_enabled, output_enabled, error_enabled, console_enabled;

static void advance(void) {
    next_token(&lexer, &current);
    locate(current.span);
    if (current.error_code) fail(current.error_code, "%s", current.message);
}

static int take(int kind) {
    if (current.kind != kind) return 0;
    advance();
    return 1;
}

static void expect(int kind) {
    if (!take(kind)) fail("C100", "Expected '%c'", kind);
}

static void identifier(char name[128]) {
    if (current.kind != IDENTIFIER) fail("C101", "Expected an identifier");
    strcpy(name, current.text);
    advance();
}

static void keyword(const char *expected) {
    if (current.kind != IDENTIFIER || strcmp(current.text, expected))
        fail("C102", "Expected '%s'", expected);
    advance();
}

static void imports(void) {
    if (current.kind != STRING_LITERAL || strlen(current.text) >= 32)
        fail("C103", "Invalid module path");
    char module[32];
    strcpy(module, current.text);
    advance();
    keyword("import");
    expect('{');
    do {
        if (current.kind != IDENTIFIER) fail("C101", "Expected an identifier");
        const char *name = current.text;
        int *enabled = NULL;
        if (!strcmp(name, "stdin")) enabled = &input_enabled;
        if (!strcmp(name, "stdout")) enabled = &output_enabled;
        if (!strcmp(name, "stderr")) enabled = &error_enabled;
        if (!strcmp(name, "console")) enabled = &console_enabled;
        if (!enabled) fail("C201", "Unknown import '%s'", name);
        if (*enabled) fail("C202", "Duplicate import '%s'", name);
        const char *path = enabled == &console_enabled ? "std/console" : "std/io";
        if (strcmp(module, path)) fail("C203", "'%s' belongs to '%s'", name, path);
        *enabled = 1;
        advance();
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
    if (current.kind == STRING_LITERAL) {
        emit('S');
        for (size_t i = 0; current.text[i]; i++) emit(current.text[i]);
        emit(0);
        advance();
        return TEXT;
    }
    if (current.kind == INTEGER_LITERAL) {
        emit('N');
        for (int shift = 0; shift < 32; shift += 8) emit(current.number >> shift);
        advance();
        return INTEGER;
    }
    if (current.kind != IDENTIFIER) fail("C104", "Expected an expression");
    if (input_enabled && !strcmp(current.text, "stdin")) {
        advance();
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
        if (!strcmp(current.text, locals[i].name)) {
            emit('L');
            emit(i);
            advance();
            return locals[i].type;
        }
    }
    fail("C001", "Unknown variable '%s'", current.text);
}

static Type expression(unsigned precedence, unsigned nesting) {
    if (nesting > 128) fail("C105", "Expression nesting limit exceeded");
    Type type = primary(nesting);
    for (;;) {
        int op = current.kind;
        unsigned rank = op == '*' ? 2 : (op == '+' || op == '-') ? 1 : 0;
        if (rank <= precedence) return type;
        Span operator_span = current.span;
        advance();
        Type rhs = expression(rank, nesting + 1);
        if (type != INTEGER || rhs != INTEGER) {
            locate(operator_span);
            fail("C204", "Operator '%c' expects integer operands", op);
        }
        emit(op);
    }
}

static void declaration(void) {
    if (local_count == SLOTS) fail("C205", "Too many variables");
    Local *local = &locals[local_count];
    Span name = current.span;
    identifier(local->name);
    for (size_t i = 0; i < local_count; i++) {
        if (!strcmp(local->name, locals[i].name)) {
            locate(name);
            fail("C206", "Duplicate variable '%s'", local->name);
        }
    }
    expect('=');
    local->type = expression(0, 0);
    emit('V');
    emit(local_count++);
}

static void output(void) {
    const char *name = current.text;
    int log = console_enabled && !strcmp(name, "console");
    int err = error_enabled && !strcmp(name, "stderr");
    if (!log && !err && !(output_enabled && !strcmp(name, "stdout")))
        fail("C207", "Unknown output target '%s'", name);
    advance();
    expect('.');
    keyword(log ? "log" : "writeLine");
    expect('(');
    Span argument = current.span;
    Type type = expression(0, 0);
    if (!log && type != TEXT) {
        locate(argument);
        fail("C208", "writeLine expects a string");
    }
    expect(')');
    expect('!');
    emit(err ? 'E' : 'W');
}

void compile_script(FILE *source) {
    local_count = 0;
    input_enabled = output_enabled = error_enabled = console_enabled = 0;
    start_lexer(&lexer, source);
    advance();
    while (current.kind != EOF) {
        if (current.kind != IDENTIFIER) fail("C101", "Expected an identifier");
        if (!strcmp(current.text, "from")) {
            advance();
            imports();
        } else {
            if (!strcmp(current.text, "let")) {
                advance();
                declaration();
            } else {
                output();
            }
            expect(';');
        }
    }
}
