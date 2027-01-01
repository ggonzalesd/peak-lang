// Tells the types of `f<int>(x)` from the comparison `a < b`, as `closes_types`
// does in crates/syntax. Tree-sitter only takes scanners in C.

#include "tree_sitter/parser.h"

enum { TYPES_OPEN };

static void advance(TSLexer *lexer) { lexer->advance(lexer, false); }

static bool is_space(int32_t c) { return c == ' ' || (c >= '\t' && c <= '\r'); }

static bool is_word(int32_t c) {
  return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_';
}

// Skips spaces and comments. False if there is a `/` that starts no comment.
static bool skip_blank(TSLexer *lexer) {
  for (;;) {
    while (is_space(lexer->lookahead)) advance(lexer);
    if (lexer->lookahead != '/') return true;
    advance(lexer);
    if (lexer->lookahead != '/') return false;
    while (lexer->lookahead != '\n' && !lexer->eof(lexer)) advance(lexer);
  }
}

// After the first `<`. True if only types go before its `>` and a call, a member
// or a literal goes after it.
static bool closes_types(TSLexer *lexer) {
  unsigned depth = 1;
  while (depth > 0) {
    if (!skip_blank(lexer)) return false;
    int32_t c = lexer->lookahead;
    if (is_word(c)) {
      while (is_word(lexer->lookahead)) advance(lexer);
      continue;
    }
    advance(lexer);
    switch (c) {
      case '<':
        if (lexer->lookahead == '<' || lexer->lookahead == '=') return false;
        depth++;
        break;
      case '>':
        if (lexer->lookahead == '=') return false;
        depth--;
        break;
      case '-':
        if (lexer->lookahead != '>') return false;
        advance(lexer);
        break;
      // `math.Point`. Another member, as in `a < b.c`, is a comparison.
      case '.':
        if (lexer->lookahead < 'A' || lexer->lookahead > 'Z') return false;
        break;
      // Task<int ! string>.
      case '!':
        if (lexer->lookahead == '=') return false;
        break;
      case ',':
      case '[':
      case ']':
      case '(':
      case ')':
        break;
      default:
        return false;
    }
  }
  if (!skip_blank(lexer)) return false;
  int32_t next = lexer->lookahead;
  if (next != '.') return next == '(' || next == '{';
  advance(lexer);
  return lexer->lookahead != '.';
}

void *tree_sitter_peak_external_scanner_create(void) { return NULL; }

void tree_sitter_peak_external_scanner_destroy(void *state) { (void)state; }

unsigned tree_sitter_peak_external_scanner_serialize(void *state, char *buffer) {
  (void)state;
  (void)buffer;
  return 0;
}

void tree_sitter_peak_external_scanner_deserialize(void *state, const char *buffer, unsigned length) {
  (void)state;
  (void)buffer;
  (void)length;
}

bool tree_sitter_peak_external_scanner_scan(void *state, TSLexer *lexer, const bool *valid) {
  (void)state;
  if (!valid[TYPES_OPEN]) return false;
  while (is_space(lexer->lookahead)) lexer->advance(lexer, true);
  if (lexer->lookahead != '<') return false;
  advance(lexer);
  if (lexer->lookahead == '<' || lexer->lookahead == '=') return false;
  lexer->mark_end(lexer);
  lexer->result_symbol = TYPES_OPEN;
  return closes_types(lexer);
}
