#include "lexer.h"
#include <ctype.h>
#include <stdlib.h>
#include <string.h>

static void read_char(Lexer *lexer) {
  size_t offset = lexer->cursor.offset;
  lexer->current = offset < lexer->length ? (unsigned char)lexer->source[offset] : EOF;
}

void start_lexer(Lexer *lexer, const char *source, size_t length) {
  *lexer = (Lexer){ .source = source, .length = length, .cursor = { .line = 1, .column = 1 } };
  read_char(lexer);
}

char *read_source(FILE *file, size_t *length) {
  size_t capacity = 4096;
  char *source = malloc(capacity);
  *length = 0;
  while (source) {
    *length += fread(source + *length, 1, capacity - *length, file);
    if (*length < capacity) {
      if (!ferror(file)) return source;
      break;
    }
    char *larger = realloc(source, capacity *= 2);
    if (!larger) break;
    source = larger;
  }
  free(source);
  return NULL;
}

int token_is(const Token *token, const char *text) {
  return token->kind == IDENTIFIER && strlen(text) == token->length &&
         !memcmp(token->text, text, token->length);
}

static void advance(Lexer *lexer) {
  lexer->cursor.offset++;
  if (lexer->current == '\n') {
    lexer->cursor.line++;
    lexer->cursor.column = 1;
  } else {
    lexer->cursor.column++;
  }
  read_char(lexer);
}

static void invalid(Token *token, const char *code, const char *message) {
  token->error_code = code;
  token->message = message;
}

static void begin(Lexer *lexer, Token *token) {
  while (isspace(lexer->current)) advance(lexer);
  token->span = lexer->cursor;
  token->error_code = NULL;
  token->message = NULL;
  token->kind = lexer->current;
  token->text = lexer->source + lexer->cursor.offset;
  token->length = 0;
}

static void finish(Lexer *lexer, Token *token) {
  token->span.length = lexer->cursor.offset - token->span.offset;
}

void next_token(Lexer *lexer, Token *token) {
  begin(lexer, token);
  if (lexer->current == EOF) {
    return;
  }
  size_t n = 0;
  int label = lexer->current == '\'';
  if (label) {
    advance(lexer);
    token->text++;
  }
  if (isalpha(lexer->current) || lexer->current == '_') {
    token->kind = label ? LABEL : IDENTIFIER;
    while (isalnum(lexer->current) || lexer->current == '_') {
      if (n == 127) {
        invalid(token, "C002", "Identifier too long");
        return;
      }
      n++;
      advance(lexer);
    }
  } else if (label) {
    finish(lexer, token);
    invalid(token, "C007", "Expected a loop label after apostrophe");
    return;
  } else if (isdigit(lexer->current)) {
    token->kind = INTEGER_LITERAL;
    int64_t number = 0;
    while (isdigit(lexer->current)) {
      if (number <= INT32_MAX) number = number * 10 + lexer->current - '0';
      advance(lexer);
    }
    finish(lexer, token);
    if (number > INT32_MAX) {
      invalid(token, "C003", "Integer out of range");
      return;
    }
    token->number = (int32_t)number;
    return;
  } else if (lexer->current == '"') {
    token->kind = STRING_LITERAL;
    advance(lexer);
    token->text++;
    while (lexer->current != '"') {
      if (lexer->current == EOF || lexer->current == '\n' || lexer->current == '\r') {
        finish(lexer, token);
        invalid(token, "C004", "Unterminated string");
        return;
      }
      if (lexer->current == '\\' || !lexer->current) {
        token->span = lexer->cursor;
        invalid(token, "C005", "Invalid string byte or unsupported escape");
        return;
      }
      n++;
      advance(lexer);
    }
    advance(lexer);
  } else {
    if (!lexer->current || !strchr("{}();,.*+-=!:<>?", lexer->current)) {
      invalid(token, "C006", "Unexpected character");
      return;
    }
    advance(lexer);
    if (token->kind == '.' && lexer->current == '.') {
      token->kind = RANGE;
      advance(lexer);
      if (lexer->current == '=') {
        token->kind = RANGE_INCLUSIVE;
        advance(lexer);
      }
    } else if (token->kind == '-' && lexer->current == '>') {
      token->kind = ARROW;
      advance(lexer);
    } else if (token->kind == '=' && lexer->current == '>') {
      token->kind = FAT_ARROW;
      advance(lexer);
    } else if (lexer->current == '=' && strchr("=!<>", token->kind)) {
      switch (token->kind) {
        case '=': token->kind = EQUAL; break;
        case '!': token->kind = DIFFERENT; break;
        case '<': token->kind = LESS_EQUAL; break;
        case '>': token->kind = GREATER_EQUAL; break;
      }
      advance(lexer);
    }
  }
  token->length = n;
  finish(lexer, token);
}
