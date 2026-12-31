#define _POSIX_C_SOURCE 200809L
#include "diagnostics.h"
#include "compiler/lexer.h"
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static const char red[] = "\033[1;31m";
static const char reset[] = "\033[0m";

static FILE *output;

void report_to(FILE *file) {
  output = file;
}

int use_color(void) {
  const char *plain = getenv("NO_COLOR");
  if (plain && *plain) return 0;
  const char *force = getenv("CLICOLOR_FORCE");
  if (force && *force && strcmp(force, "0")) return 1;
  const char *term = getenv("TERM");
  return isatty(fileno(output)) && term && strcmp(term, "dumb");
}

static const char *style(const Token *token) {
  switch (token->kind) {
    case STRING_LITERAL: case LONG_STRING_LITERAL: case CHARACTER_LITERAL: return "\033[32m";
    case INTEGER_LITERAL: case FLOAT_LITERAL: return "\033[33m";
    case IDENTIFIER:
      if (token_is(token, "let") || token_is(token, "const") || token_is(token, "from") ||
        token_is(token, "import") || token_is(token, "export") || token_is(token, "await"))
        return "\033[1;35m";
      return "";
    case COMMENT: return "\033[2m";
    case '+': case '-': case '*': case '/': case '%': case '=': case '!':
    case '&': case '|': case '^': case '~': case SHIFT_LEFT: return "\033[36m";
    default: return "";
  }
}

static void highlight(const char *line, size_t length, Span span) {
  Lexer lexer;
  Token token;
  start_lexer(&lexer, line, length);
  lexer.keep_comments = 1;
  size_t written = 0;
  size_t mark = span.column - 1;
  while (written < length) {
    next_token(&lexer, &token);
    if (token.kind == EOF || token.span.line != 1) break;
    size_t start = token.span.offset;
    size_t end = start + token.span.length;
    if (start > length || end > length) break;
    fwrite(line + written, 1, start - written, output);
    if (token.error_code) {
      if (start < mark && mark < length) {
        fwrite(line + start, 1, mark - start, output);
        start = mark;
      }
      if (end <= start && start < length) end = start + 1;
    }
    const char *color = start == mark ? red : style(&token);
    if (*color) fputs(color, output);
    fwrite(line + start, 1, end - start, output);
    if (*color) fputs(reset, output);
    written = end;
    if (token.error_code) break;
  }
  fwrite(line + written, 1, length - written, output);
}

// Reads the line at the current position of the file.
static void excerpt(FILE *source, const Span *span, int color) {
  char *line = NULL;
  size_t capacity = 0;
  if (getline(&line, &capacity, source) < 0) {
    if (!feof(source) || !line) {
      free(line);
      return;
    }
    line[0] = 0;
  }
  size_t length = strcspn(line, "\r\n");
  int width = fprintf(output, "%zu | ", span->line);
  if (color) highlight(line, length, *span);
  else fwrite(line, 1, length, output);
  fprintf(output, "\n%*s | ", width - 3, "");
  for (size_t i = 0; i < span->column - 1 && i < length; i++)
    fputc(line[i] == '\t' ? '\t' : ' ', output);
  if (color) fputs(red, output);
  fputc('^', output);
  for (size_t i = 1; i < span->length; i++) fputc('~', output);
  if (color) fputs(reset, output);
  fputc('\n', output);
  free(line);
}

void report_compile(const Diagnostic *error) {
  Span span = error->span;
  int color = use_color();
  fprintf(output, "%s", error->path);
  if (span.line) fprintf(output, ":%zu:%zu", span.line, span.column);
  fprintf(output, ": %serror[%s]%s: %s\n", color ? red : "", error->code,
      color ? reset : "", error->message);
  if (!span.line) return;

  FILE *source = fopen(error->path, "rb");
  if (!source) return;
  size_t start = span.offset - (span.column - 1);
  if (fseek(source, (long)start, SEEK_SET) == 0) excerpt(source, &span, color);
  fclose(source);
}

void report_runtime(const char *path, const Program *program, const Trace *trace, const char *message, int from_source) {
  int color = use_color();
  const char *start = color ? red : "", *end = color ? reset : "";
  SourcePosition position;
  if (!find_position(program, trace->offset, &position)) {
    fprintf(output, "%s: %sruntime error%s (byte %zu): %s\n", path, start, end, trace->offset, message);
    return;
  }
  char file[sizeof((Diagnostic *)0)->path];
  snprintf(file, sizeof file, "%.*s", (int)position.path_length, position.path);
  const char *kind = trace->detail ? "assert failed" : "runtime error";
  fprintf(output, "%s:%u:%u: %s%s%s%s%s\n", file, position.line, position.column, start, kind, end, *message ? ": " : "", message);
  FILE *source = from_source ? fopen(file, "rb") : NULL;
  unsigned line = 1;
  for (int c; source && line < position.line && (c = getc(source)) != EOF;) line += c == '\n';
  Span span = { .line = position.line, .column = position.column, .length = 1 };
  if (source && line == position.line) excerpt(source, &span, color);
  if (source) fclose(source);
  if (trace->detail && *trace->detail) fprintf(output, "%s\n", trace->detail);
  for (unsigned i = 0; i < trace->call_count && i < MAX_TRACE; i++)
    if (find_position(program, trace->calls[i], &position))
      fprintf(output, "  called from %.*s:%u:%u\n", (int)position.path_length, position.path, position.line, position.column);
  if (trace->call_count > MAX_TRACE) fprintf(output, "  and %u more calls\n", trace->call_count - MAX_TRACE);
}
