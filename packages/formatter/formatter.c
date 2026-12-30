#include "formatter.h"
#include <string.h>
#include "compiler/lexer.h"

static int needs_space(int previous, int current) {
  if (!previous || previous == '(' || previous == '.' || previous == RANGE || previous == RANGE_INCLUSIVE) return 0;
  switch (current) {
    case '(': return previous != IDENTIFIER;
    case RANGE: case RANGE_INCLUSIVE: case ':': return 0;
    case ';': case ',': case '.': case ')': case '!': case '?': return 0;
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
  unsigned indent = 0;
  unsigned parentheses = 0;
  unsigned block_parens[LIMIT + 1] = {0};
  int importing = 0;
  int type_argument = 0;
  unsigned generic_indent[LIMIT + 1] = {0};
  int generic_name = 0;
  int control_word = 0;
  int return_type = 0;
  int struct_word = 0;
  for (;;) {
    next_token(&lexer, &token);
    if (token.kind == EOF && !token.error_code) break;
    if (token.error_code) return token.message;

    if (token.kind == IDENTIFIER && !strcmp(token.text, "import")) importing = 1;
    int closing = token.kind == '}';
    int after_block = previous == '}' && token.kind != '=' && token.kind != '{' &&
                      !(type_argument && token.kind == '>') && token.kind != '.' && token.kind != ';' && token.kind != ')' &&
                      token.kind != ',' && token.kind != '!' && token.kind != '?' &&
                      !(token.kind == IDENTIFIER && !strcmp(token.text, "else"));
    int next_arm = previous == ',' && indent && (!type_argument || indent > generic_indent[type_argument]) && parentheses == block_parens[indent];
    if (closing && !importing && indent) indent--;
    if ((closing && !importing) || next_arm || previous == ';' || (!importing && (previous == '{' || after_block))) {
      fputc('\n', output);
      if (token.span.line > last_line + 1) fputc('\n', output);
      for (unsigned i = 0; i < indent; i++) fputs("  ", output);
    } else if ((token.kind == '<' && generic_name) || (type_argument && indent == generic_indent[type_argument] && previous != ',' && token.kind != '{')) {
      // Keep nested type arguments together.
    } else if ((return_type && token.kind == '!') || (previous == '}' && token.kind == '(') || needs_space(previous, token.kind) || (control_word && token.kind == '(')) {
      fputc(' ', output);
    }
    if (!copy_token(source, output, token.span)) return "Cannot copy source token";
    if (token.kind == ARROW) return_type = 1;
    if (token.kind == '{' && !struct_word) return_type = 0;
    struct_word = token.kind == IDENTIFIER && !strcmp(token.text, "struct");
    if (token.kind == '(') parentheses++;
    if (token.kind == ')' && parentheses) parentheses--;
    if (token.kind == '{' && !importing) {
      if (indent == LIMIT) return "Block nesting limit exceeded";
      block_parens[++indent] = parentheses;
    }
    if (token.kind == ';') importing = 0;
    if (generic_name && token.kind == '<') {
      if (type_argument == LIMIT) return "Type nesting limit exceeded";
      generic_indent[++type_argument] = indent;
    }
    if (type_argument && token.kind == '>') type_argument--;
    generic_name = token.kind == IDENTIFIER && (!strcmp(token.text, "Option") || !strcmp(token.text, "Result"));
    control_word = token.kind == IDENTIFIER &&
                   (!strcmp(token.text, "if") || !strcmp(token.text, "for") || !strcmp(token.text, "return") || !strcmp(token.text, "fail"));
    previous = token.kind;
    last_line = token.span.line;
  }
  if (previous) fputc('\n', output);
  return ferror(output) ? "Write error" : NULL;
}
