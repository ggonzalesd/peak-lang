#ifndef CAUCE_LEXER_H
#define CAUCE_LEXER_H

#include "compiler.h"

// Single-byte punctuation uses its own character code.
enum { IDENTIFIER = 256, STRING_LITERAL, INTEGER_LITERAL, STACK_WORD };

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
int starts_script(const Token *first);
void next_word(Lexer *lexer, Token *token);

#endif
