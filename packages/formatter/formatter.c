#include "formatter.h"
#include "compiler/lexer.h"

static int needs_space(int previous, int current) {
    if (!previous || previous == '(' || previous == '.') return 0;
    switch (current) {
        case '(': return previous != IDENTIFIER;
        case ';': case ',': case '.': case ')': case '!': return 0;
        default: return 1;
    }
}

// Copy the exact spelling, including quotes, UTF-8 bytes and leading zeros.
// The lexer holds one lookahead character beyond the end of the token.
static int copy_token(FILE *source, FILE *output, Span span) {
    long resume = ftell(source);
    if (resume < 0 || fseek(source, (long)span.offset, SEEK_SET)) return 0;
    for (size_t i = 0; i < span.length; i++) {
        int c = fgetc(source);
        if (c == EOF || fputc(c, output) == EOF) return 0;
    }
    return fseek(source, resume, SEEK_SET) == 0;
}

const char *format_script(FILE *source, FILE *output) {
    Lexer lexer;
    Token token;
    start_lexer(&lexer, source);
    int previous = 0;
    size_t last_line = 0;
    for (;;) {
        next_token(&lexer, &token);
        if (token.kind == EOF && !token.error_code) break;
        if (!previous && !starts_script(&token)) return "Formatting requires script syntax";
        if (token.error_code) return token.message;

        if (previous == ';') {
            fputc('\n', output);
            if (token.span.line > last_line + 1) fputc('\n', output);
        } else if (needs_space(previous, token.kind)) {
            fputc(' ', output);
        }
        if (!copy_token(source, output, token.span)) return "Cannot copy source token";
        previous = token.kind;
        last_line = token.span.line;
    }
    if (previous) fputc('\n', output);
    return ferror(output) ? "Write error" : NULL;
}
