#ifndef CAUCE_LEXER_H
#define CAUCE_LEXER_H

#include "compiler.h"
#include <stdint.h>

// Single-byte punctuation uses its own character code.
enum { IDENTIFIER = 256, LABEL, STRING_LITERAL, INTEGER_LITERAL, ARROW, FAT_ARROW, EQUAL, DIFFERENT, LESS_EQUAL, GREATER_EQUAL, RANGE, RANGE_INCLUSIVE,
       AND, OR, ADD_ASSIGN, SUBTRACT_ASSIGN, MULTIPLY_ASSIGN, DIVIDE_ASSIGN, REMAINDER_ASSIGN, COMMENT };

// Text points into the source and excludes quotes and label apostrophes.
// Strings keep their escapes and interpolations for the parser.
typedef struct {
  int kind;
  const char *error_code;
  const char *message;
  Span span;
  const char *text;
  size_t length;
  int64_t number;
} Token;

typedef struct {
  const char *source;
  size_t length;
  int current;
  int keep_comments;  // Return comments as tokens instead of skipping them.
  Span cursor;
} Lexer;

void start_lexer(Lexer *lexer, const char *source, size_t length);
// Continue at a position inside the same source.
void seek_lexer(Lexer *lexer, Span position);
void next_token(Lexer *lexer, Token *token);
int token_is(const Token *token, const char *text);

// Returns a malloc allocation, or NULL after a read or memory error.
char *read_source(FILE *file, size_t *length);

#endif
