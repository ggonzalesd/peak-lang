#include "formatter.h"
#include <stdlib.h>
#include "compiler/lexer.h"

// The compiler accepts far less nesting than this.
enum { MAX_INDENT = 4096 };

// A minus or an exclamation mark is a prefix unless a value precedes it.
static int ends_value(const Token *token) {
  static const char *const words[] = { "return", "fail", "catch", "if", "for", "in", "match", "let", "const" };
  switch (token->kind) {
    case IDENTIFIER:
      for (size_t i = 0; i < sizeof words / sizeof *words; i++)
        if (token_is(token, words[i])) return 0;
      return 1;
    case STRING_LITERAL: case LONG_STRING_LITERAL: case INTEGER_LITERAL: case FLOAT_LITERAL: case CHARACTER_LITERAL: case ')': case ']': case '}': case '!': case '?': return 1;
    default: return 0;
  }
}

static int needs_space(int previous, int current) {
  if (!previous || previous == '@' || previous == '(' || previous == '[' || previous == '.' || previous == RANGE || previous == RANGE_INCLUSIVE) return 0;
  switch (current) {
    // A call can follow any value, as in list[0]!(1).
    case '(': return previous != IDENTIFIER && previous != ')' && previous != ']' && previous != '!' && previous != '?' &&
                     previous != INTEGER_LITERAL && previous != FLOAT_LITERAL;
    case RANGE: case RANGE_INCLUSIVE: case ':': return 0;
    // Two variants in an arm, as in .Dot | .Line(n).
    case '.': return previous == '|';
    case ';': case ',': case ')': case ']': case '!': case '?': return 0;
    default: return 1;
  }
}

static const char *format_tokens(const char *source, size_t length, FILE *output) {
  Lexer lexer;
  Token token;
  start_lexer(&lexer, source, length);
  lexer.keep_comments = 1;
  Token before = {0};
  int prefix = 0;           // The previous token is a prefix operator.
  int after_prefix = 0;     // A value cannot end at the previous token.
  int member = 0;           // The previous token is a name after a dot, even if it is a keyword.
  int previous = 0;
  int opener = 0;           // The last token that is not a comment.
  size_t last_line = 0;
  unsigned indent = 0;
  unsigned parentheses = 0;
  unsigned block_parens[MAX_INDENT + 1] = {0};
  unsigned char broken[MAX_INDENT + 1] = {0};  // The list open at each parenthesis has a value per line.
  unsigned lists = 0;                          // Broken lists around the token.
  int importing = 0;
  int type_argument = 0;
  unsigned generic_indent[MAX_INDENT + 1] = {0};
  int generic_name = 0;
  int control_word = 0;
  int return_type = 0;
  int struct_word = 0;
  unsigned char shape[MAX_INDENT + 1] = {0};  // The braces belong to the type of an anonymous struct.
  int declaring = 0;        // One before a declared name and two after it.
  int attribute = 0;        // Two inside @derive(...) and three after it.
  int type_end = 0;         // The previous token closes type arguments.
  for (;;) {
    next_token(&lexer, &token);
    if (token.kind == EOF && !token.error_code) break;
    if (token.error_code) return token.message;

    if (token.kind == '<' && before.kind == IDENTIFIER) {
      Token next;
      int comparison = !closes_types(lexer, &next) || next.kind == STRING_LITERAL || next.kind == INTEGER_LITERAL ||
                       next.kind == FLOAT_LITERAL || next.kind == CHARACTER_LITERAL ||
                       (next.kind == IDENTIFIER && !token_is(&next, "for")) ||
                       // The shift of a < b >> c, unless this is Map<string, Option<int>>.
                       (next.kind == '>' && !type_argument);
      generic_name |= !comparison || declaring == 2;
    }
    if (token_is(&token, "import") || (token.kind == '{' && token_is(&before, "export"))) importing = 1;
    int comment = token.kind == COMMENT;
    int unary = (token.kind == '-' || token.kind == '!' || token.kind == '~') && !return_type && (after_prefix || !(member || ends_value(&before)));
    int closing = token.kind == '}';
    int after_block = previous == '}' && token.kind != '=' && token.kind != '{' && token.kind != '[' && token.kind != ']' &&
                      !(type_argument && token.kind == '>') && token.kind != '.' && token.kind != ';' && token.kind != ')' &&
                      token.kind != ',' && token.kind != '!' && token.kind != '?' &&
                      !(token_is(&token, "else"));
    int next_arm = previous == ',' && indent && (!type_argument || indent > generic_indent[type_argument]) && parentheses == block_parens[indent];
    if (closing && !importing && indent) indent--;
    // A list that starts on a new line keeps one value per line.
    int list_start = opener == '[' && token.kind != ']' && token.span.line > last_line;
    if (list_start && parentheses <= MAX_INDENT) broken[parentheses] = 1, lists++;
    int in_list = parentheses <= MAX_INDENT && broken[parentheses];
    int list_end = in_list && token.kind == ']';
    if (list_end) broken[parentheses] = 0, lists--;
    int list_line = list_start || list_end || (in_list && previous == ',');
    if (comment && previous && token.span.line == last_line) {
      fputc(' ', output);
    } else if (previous == COMMENT || comment) {
      if (previous) fputc('\n', output);
      if (previous && token.span.line > last_line + 1) fputc('\n', output);
      for (unsigned i = 0; i < indent + lists; i++) fputs("  ", output);
    } else if (previous == '>' && !type_end && (token.kind == '>' || token.kind == GREATER_EQUAL) &&
               token.span.offset == before.span.offset + 1) {
      // Keep the characters of >> and >>= together.
    } else if (attribute == 3) {
      fputc('\n', output);
    } else if (list_line) {
      fputc('\n', output);
      for (unsigned i = 0; i < indent + lists; i++) fputs("  ", output);
    } else if (token.kind == '[' && (type_end || member || ends_value(&before))) {
      // Keep a position or the brackets of a type next to its value.
    } else if (type_end && token.kind == '(') {
      // Keep the arguments of a generic call together.
    } else if (prefix || (closing && !importing && previous == '{')) {
      // Keep prefix operators and empty blocks together.
    } else if ((closing && !importing) || next_arm || (previous == ';' && parentheses == block_parens[indent]) || (!importing && (previous == '{' || after_block))) {
      fputc('\n', output);
      if (token.span.line > last_line + 1) fputc('\n', output);
      for (unsigned i = 0; i < indent + lists; i++) fputs("  ", output);
    } else if (type_argument && (previous == ':' || previous == '+' || token.kind == '+' || previous == ARROW || token.kind == ARROW)) {
      fputc(' ', output);
    } else if ((token.kind == '<' && generic_name) || (type_argument && indent == generic_indent[type_argument] && previous != ',' && token.kind != '{')) {
      // Keep nested type arguments together.
    } else if ((return_type && (token.kind == '!' || (previous == '!' && token.kind == '('))) || (previous == '}' && token.kind == '(') || (unary && previous != '(' && previous != '[' && previous != RANGE && previous != RANGE_INCLUSIVE) || needs_space(previous, token.kind) || (control_word && token.kind == '(')) {
      fputc(' ', output);
    }
    // Copy the exact spelling, including quotes, UTF-8 bytes and leading zeros.
    fwrite(source + token.span.offset, 1, token.span.length, output);
    if (attribute == 3) attribute = 0;
    if (previous == '@' && token_is(&token, "derive")) attribute = 2;
    if (attribute == 2 && token.kind == ')') attribute = 3;
    if (token.kind == ARROW) return_type = 1;
    if ((token.kind == '{' && !struct_word) || token.kind == '=' || token.kind == FAT_ARROW) return_type = 0;
    if (token.kind == '}' && !importing && !shape[indent + 1]) return_type = 0;
    int anonymous = struct_word;
    struct_word = token_is(&token, "struct");
    if (struct_word || token_is(&token, "fn") || token_is(&token, "enum") || token_is(&token, "interface") ||
        token_is(&token, "type") || token_is(&token, "impl")) declaring = 1;
    else if (declaring && token.kind == IDENTIFIER) declaring = 2;
    else if (token.kind != '<' && token.kind != '>' && token.kind != ',' && token.kind != '[' && token.kind != ']') declaring = 0;
    if (token.kind == '(' || token.kind == '[') parentheses++;
    if ((token.kind == ')' || token.kind == ']') && parentheses) parentheses--;
    if (token.kind == '{' && !importing) {
      if (indent == MAX_INDENT) return "Block nesting limit exceeded";
      block_parens[++indent] = parentheses;
      shape[indent] = anonymous;
    }
    if (token.kind == ';') importing = return_type = 0;
    if (generic_name && token.kind == '<') {
      if (type_argument == MAX_INDENT) return "Type nesting limit exceeded";
      generic_indent[++type_argument] = indent;
    }
    type_end = type_argument && token.kind == '>';
    if (type_end) type_argument--;
    generic_name = (token_is(&token, "Option") || token_is(&token, "Result"));
    control_word = (token_is(&token, "let") || token_is(&token, "const") || token_is(&token, "in") || token_is(&token, "if") || token_is(&token, "for") || token_is(&token, "return") || token_is(&token, "fail") || token_is(&token, "catch") || token_is(&token, "match"));
    prefix = after_prefix = unary;
    member = before.kind == '.' && token.kind == IDENTIFIER;
    before = token;
    previous = token.kind;
    if (!comment) opener = previous;
    last_line = token.span.line;
    // A text between backticks can have several lines.
    for (size_t i = 0; token.kind == LONG_STRING_LITERAL && i < token.length; i++) last_line += token.text[i] == '\n';
  }
  if (previous) fputc('\n', output);
  return ferror(output) ? "Write error" : NULL;
}

const char *format_script(FILE *input, FILE *output) {
  size_t length;
  char *source = read_source(input, &length);
  if (!source) return "Read error";
  const char *error = format_tokens(source, length, output);
  free(source);
  return error;
}
