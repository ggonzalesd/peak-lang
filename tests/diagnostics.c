#include "compiler/compiler.h"
#include <string.h>

static int check_span(const char *source, const char *code, size_t line,
                      size_t column, size_t offset, size_t length) {
    FILE *input = tmpfile();
    if (!input) return 0;
    if (fputs(source, input) == EOF || fseek(input, 0, SEEK_SET)) {
        fclose(input);
        return 0;
    }
    Program program;
    Diagnostic error;
    int ok = compile_source(input, "editor.cau", &program, &error);
    fclose(input);
    if (ok || !error.code || strcmp(error.code, code) ||
        strcmp(error.path, "editor.cau") || error.span.line != line ||
        error.span.column != column || error.span.offset != offset ||
        error.span.length != length) {
        fprintf(stderr, "Unexpected diagnostic for %s: %s\n", code, source);
        return 0;
    }
    return 1;
}

int main(void) {
    if (!check_span("let x = 1;\r\nlet total = price * 3;", "C001", 2, 13, 24, 5))
        return 1;
    if (!check_span("let x = 1", "C100", 1, 10, 9, 0)) return 1;
    if (!check_span("let x = 2147483648;", "C003", 1, 9, 8, 10)) return 1;
    if (!check_span("let x = \"a\" + 2;", "C204", 1, 13, 12, 1)) return 1;
    puts("OK: structured diagnostics");
    return 0;
}
