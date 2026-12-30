#define _POSIX_C_SOURCE 200809L
#include "diagnostics.h"
#include "compiler/lexer.h"
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static const char red[] = "\033[1;31m";
static const char reset[] = "\033[0m";

static int use_color(void) {
    const char *plain = getenv("NO_COLOR");
    if (plain && *plain) return 0;
    const char *force = getenv("CLICOLOR_FORCE");
    if (force && *force && strcmp(force, "0")) return 1;
    const char *term = getenv("TERM");
    return isatty(STDERR_FILENO) && term && strcmp(term, "dumb");
}

static const char *style(const Token *token) {
    switch (token->kind) {
        case STRING_LITERAL: return "\033[32m";
        case INTEGER_LITERAL: return "\033[33m";
        case IDENTIFIER:
            if (!strcmp(token->text, "let") || !strcmp(token->text, "from") ||
                !strcmp(token->text, "import") || !strcmp(token->text, "await"))
                return "\033[1;35m";
            return "";
        case '+': case '-': case '*': case '=': case '!': return "\033[36m";
        default: return "";
    }
}

static void highlight(FILE *source, const char *line, size_t length, Span span) {
    Lexer lexer;
    Token token;
    start_lexer(&lexer, source);
    size_t written = 0;
    size_t mark = span.column - 1;
    while (written < length) {
        next_token(&lexer, &token);
        if (token.kind == EOF || token.span.line != 1) break;
        size_t start = token.span.offset;
        size_t end = start + token.span.length;
        if (start > length || end > length) break;
        fwrite(line + written, 1, start - written, stderr);
        if (token.error_code) {
            if (start < mark && mark < length) {
                fwrite(line + start, 1, mark - start, stderr);
                start = mark;
            }
            if (end <= start && start < length) end = start + 1;
        }
        const char *color = start == mark ? red : style(&token);
        if (*color) fputs(color, stderr);
        fwrite(line + start, 1, end - start, stderr);
        if (*color) fputs(reset, stderr);
        written = end;
        if (token.error_code) break;
    }
    fwrite(line + written, 1, length - written, stderr);
}

void report_compile(const Diagnostic *error) {
    Span span = error->span;
    int color = use_color();
    fprintf(stderr, "%s", error->path);
    if (span.line) fprintf(stderr, ":%zu:%zu", span.line, span.column);
    fprintf(stderr, ": %serror[%s]%s: %s\n", color ? red : "", error->code,
            color ? reset : "", error->message);
    if (!span.line) return;

    FILE *source = fopen(error->path, "rb");
    if (!source) return;
    size_t start = span.offset - (span.column - 1);
    char *line = NULL;
    size_t capacity = 0;
    if (fseek(source, (long)start, SEEK_SET) == 0) {
        if (getline(&line, &capacity, source) < 0) {
            if (!feof(source) || !line) {
                free(line);
                fclose(source);
                return;
            }
            line[0] = 0;
        }
        size_t length = strcspn(line, "\r\n");
        int width = fprintf(stderr, "%zu | ", span.line);
        if (color && fseek(source, (long)start, SEEK_SET) == 0)
            highlight(source, line, length, span);
        else
            fwrite(line, 1, length, stderr);
        fprintf(stderr, "\n%*s | ", width - 3, "");
        for (size_t i = 0; i < span.column - 1 && i < length; i++)
            fputc(line[i] == '\t' ? '\t' : ' ', stderr);
        if (color) fputs(red, stderr);
        fputc('^', stderr);
        for (size_t i = 1; i < span.length; i++) fputc('~', stderr);
        if (color) fputs(reset, stderr);
        fputc('\n', stderr);
    }
    free(line);
    fclose(source);
}
