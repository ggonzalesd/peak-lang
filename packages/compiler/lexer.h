#ifndef CAUCE_LEXER_H
#define CAUCE_LEXER_H

#include "compiler.h"

// Single-byte punctuation uses its own character code.
enum { IDENTIFIER = 256, LABEL, STRING_LITERAL, INTEGER_LITERAL, ARROW, FAT_ARROW, EQUAL, DIFFERENT, LESS_EQUAL, GREATER_EQUAL, RANGE, RANGE_INCLUSIVE };

typedef struct {
  int kind;
  const char *error_code;
  const char *message;
  Span span;
  char text[LIMIT + 1];
  int32_t number;
} Token;

typedef struct {
  FILE *file;
  int current;
  Span cursor;
} Lexer;

void start_lexer(Lexer *lexer, FILE *file);
void next_token(Lexer *lexer, Token *token);

#endif
