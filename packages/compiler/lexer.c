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

void seek_lexer(Lexer *lexer, Span position) {
  lexer->cursor = position;
  lexer->cursor.length = 0;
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

static int at_comment(const Lexer *lexer) {
  size_t offset = lexer->cursor.offset;
  return lexer->length - offset > 1 && !memcmp(lexer->source + offset, "//", 2);
}

static void begin(Lexer *lexer, Token *token) {
  for (;;) {
    while (isspace(lexer->current)) advance(lexer);
    if (lexer->keep_comments || !at_comment(lexer)) break;
    while (lexer->current != EOF && lexer->current != '\n') advance(lexer);
  }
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

// Find the closing quote. Interpolated expressions can contain strings.
static int scan_string(Lexer *lexer, Token *token, unsigned nesting) {
  if (nesting > 32) {
    finish(lexer, token);
    invalid(token, "C106", "String nesting limit exceeded");
    return 0;
  }
  unsigned braces = 0;
  advance(lexer);
  while (braces || lexer->current != '"') {
    int c = lexer->current;
    if (c == EOF || c == '\n' || c == '\r') {
      finish(lexer, token);
      invalid(token, "C004", "Unterminated string");
      return 0;
    }
    if (c == '"') {
      if (!scan_string(lexer, token, nesting + 1)) return 0;
      continue;
    }
    Span position = lexer->cursor;
    if (c == '\\' && !braces) {
      advance(lexer);
      c = lexer->current == EOF || !strchr("nrt\"\\{}", lexer->current) ? 0 : lexer->current;
    }
    if (!c) {
      token->span = position;
      invalid(token, "C005", "Invalid string byte or unsupported escape");
      return 0;
    }
    if (c == '{' && lexer->cursor.offset == position.offset) braces++;
    if (c == '}' && braces) braces--;
    advance(lexer);
  }
  advance(lexer);
  return 1;
}

void next_token(Lexer *lexer, Token *token) {
  begin(lexer, token);
  if (lexer->current == EOF) {
    return;
  }
  if (at_comment(lexer)) {
    token->kind = COMMENT;
    while (lexer->current != EOF && lexer->current != '\n' && lexer->current != '\r') advance(lexer);
    finish(lexer, token);
    token->length = token->span.length;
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
    // The parser accepts one more than INT32_MAX after a minus sign.
    if (number > INT32_MAX + 1LL) {
      invalid(token, "C003", "Integer out of range");
      return;
    }
    token->number = number;
    return;
  } else if (lexer->current == '"') {
    token->kind = STRING_LITERAL;
    token->text++;
    if (!scan_string(lexer, token, 0)) return;
    n = lexer->cursor.offset - token->span.offset - 2;
  } else {
    if (!lexer->current || !strchr("{}();,.*+-=!:<>?/%&|", lexer->current)) {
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
    } else if (token->kind == '&' || token->kind == '|') {
      if (lexer->current != token->kind) {
        token->span.length = 0;
        invalid(token, "C006", "Unexpected character");
        return;
      }
      token->kind = token->kind == '&' ? AND : OR;
      advance(lexer);
    } else if (token->kind == '-' && lexer->current == '>') {
      token->kind = ARROW;
      advance(lexer);
    } else if (token->kind == '=' && lexer->current == '>') {
      token->kind = FAT_ARROW;
      advance(lexer);
    } else if (lexer->current == '=' && strchr("=!<>+-*/%", token->kind)) {
      switch (token->kind) {
        case '+': token->kind = ADD_ASSIGN; break;
        case '-': token->kind = SUBTRACT_ASSIGN; break;
        case '*': token->kind = MULTIPLY_ASSIGN; break;
        case '/': token->kind = DIVIDE_ASSIGN; break;
        case '%': token->kind = REMAINDER_ASSIGN; break;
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
