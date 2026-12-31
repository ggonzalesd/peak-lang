#include "lexer.h"
#include "bytecode/text.h"
#include <ctype.h>
#include <errno.h>
#include <float.h>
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

int closes_types(Lexer lexer, Token *next) {
  for (unsigned depth = 1; depth;) {
    next_token(&lexer, next);
    if (next->error_code) return 0;
    switch (next->kind) {
      case '<': depth++; break;
      case '>': depth--; break;
      case IDENTIFIER: case INTEGER_LITERAL: case ',': case '[': case ']': case '(': case ')': case ARROW: break;
      default: return 0;
    }
  }
  next_token(&lexer, next);
  return 1;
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

// Read {1F600} after \u.
static int scan_unicode(Lexer *lexer, unsigned *point) {
  *point = 0;
  advance(lexer);
  if (lexer->current != '{') return 0;
  advance(lexer);
  unsigned digits = 0;
  for (; isxdigit(lexer->current) && digits < 6; digits++) {
    int c = tolower(lexer->current);
    *point = *point * 16 + (unsigned)(isdigit(c) ? c - '0' : c - 'a' + 10);
    advance(lexer);
  }
  if (lexer->current != '}' || !digits || !valid_character(*point)) return 0;
  advance(lexer);
  return 1;
}

static int following(const Lexer *lexer) {
  size_t offset = lexer->cursor.offset + 1;
  return offset < lexer->length ? (unsigned char)lexer->source[offset] : EOF;
}

// A char inside an interpolated expression, such as '"' or '}'.
static void skip_character(Lexer *lexer) {
  size_t left = lexer->length - lexer->cursor.offset;
  const char *text = lexer->source + lexer->cursor.offset;
  size_t end = 1;
  if (left > 2 && text[1] == '\\') {
    end = 3;
    while (end < left && end < 12 && text[end] != '\'' && text[end] != '\n') end++;
  } else if (left > 2 && text[1] != '\n') {
    end = 2;
    while (end < left && ((unsigned char)text[end] & 0xc0) == 0x80) end++;
  }
  size_t count = end < left && text[end] == '\'' ? end + 1 : 1;
  while (count--) advance(lexer);
}

// Find the closing quote. Interpolated expressions can contain strings. They
// start with { between double quotes and with ${ between backticks.
static int scan_string(Lexer *lexer, Token *token, unsigned nesting) {
  if (nesting > 32) {
    finish(lexer, token);
    invalid(token, "C106", "String nesting limit exceeded");
    return 0;
  }
  unsigned braces = 0;
  int quote = lexer->current;
  Span start = lexer->cursor;
  advance(lexer);
  while (braces || lexer->current != quote) {
    int c = lexer->current;
    if (c == EOF || (quote == '"' && (c == '\n' || c == '\r'))) {
      finish(lexer, token);
      if (quote == '`') {
        // Not all the lines until the end of the file.
        token->span = start;
        token->span.length = 1;
      }
      invalid(token, "C004", quote == '`' ? "This text has no closing `" : "Unterminated string");
      return 0;
    }
    if (braces && (c == '"' || c == '`')) {
      if (!scan_string(lexer, token, nesting + 1)) return 0;
      continue;
    }
    if (c == '\'' && braces) {
      skip_character(lexer);
      continue;
    }
    if (braces && at_comment(lexer)) {
      while (lexer->current != EOF && lexer->current != '\n') advance(lexer);
      continue;
    }
    Span position = lexer->cursor;
    if (c == '\\' && !braces) {
      advance(lexer);
      unsigned point;
      int unicode = lexer->current == 'u';
      if (unicode && scan_unicode(lexer, &point)) continue;
      const char *escapes = quote == '`' ? "nrt`\\$" : "nrt\"\\{}";
      c = unicode || lexer->current == EOF || !strchr(escapes, lexer->current) ? 0 : lexer->current;
    }
    // A line can end with \r\n, but a loose \r is an error.
    if (c == '\r' && !braces && lexer->cursor.offset == position.offset && following(lexer) != '\n') c = 0;
    if (!c) {
      token->span = position;
      invalid(token, "C005", "Invalid string byte or unsupported escape");
      return 0;
    }
    int raw = lexer->cursor.offset == position.offset;
    if (raw && c == '$' && !braces && quote == '`' && following(lexer) == '{') {
      advance(lexer);
      braces = 1;
    } else if (raw && c == '{' && (braces || quote == '"')) {
      braces++;
    } else if (c == '}' && braces) {
      braces--;
    }
    advance(lexer);
  }
  advance(lexer);
  return 1;
}

// Copy digits without their separators. Each _ needs a digit on both sides.
static int scan_digits(Lexer *lexer, int base, char *text, size_t *count) {
  size_t start = *count;
  while (isalnum(lexer->current) || lexer->current == '_') {
    int c = tolower(lexer->current);
    if (c == '_') {
      if (*count == start || !isxdigit(following(lexer))) return 0;
    } else {
      if (base == 10 && c == 'e' && *count > start) return 1;
      int digit = isdigit(c) ? c - '0' : c - 'a' + 10;
      if (digit >= base || *count == 127) return 0;
      text[(*count)++] = c;
    }
    advance(lexer);
  }
  return *count > start;
}

static int scan_literal(Lexer *lexer, Token *token) {
  char text[131];
  size_t count = 0;
  int base = 10;
  if (lexer->current == '0') {
    int prefix = following(lexer);
    base = prefix == 'x' ? 16 : prefix == 'b' ? 2 : prefix == 'o' ? 8 : 10;
  }
  if (base != 10) {
    advance(lexer);
    advance(lexer);
  }
  if (!scan_digits(lexer, base, text, &count)) return 0;
  if (base == 10 && lexer->current == '.' && isdigit(following(lexer))) {
    token->kind = FLOAT_LITERAL;
    text[count++] = '.';
    advance(lexer);
    if (!scan_digits(lexer, 10, text, &count)) return 0;
  }
  if (base == 10 && tolower(lexer->current) == 'e') {
    token->kind = FLOAT_LITERAL;
    text[count++] = 'e';
    advance(lexer);
    if (lexer->current == '-' || lexer->current == '+') {
      text[count++] = lexer->current;
      advance(lexer);
    }
    if (!scan_digits(lexer, 10, text, &count) || isalpha(lexer->current)) return 0;
  }
  text[count] = 0;
  if (token->kind == FLOAT_LITERAL) {
    token->real = strtod(text, NULL);
    return token->real <= DBL_MAX;
  }
  errno = 0;
  token->number = strtoull(text, NULL, base);
  if (!errno) return 1;
  invalid(token, "C003", "Integer out of range");
  return 0;
}

static void scan_number(Lexer *lexer, Token *token) {
  token->kind = INTEGER_LITERAL;
  int valid = scan_literal(lexer, token);
  while (!valid && (isalnum(lexer->current) || lexer->current == '_')) advance(lexer);
  finish(lexer, token);
  if (!valid && !token->error_code) invalid(token, "C003", "Invalid number");
}

// A quoted character, unlike a loop label, has a closing apostrophe.
static int at_character(const Lexer *lexer, unsigned *point, size_t *size) {
  char text[CHARACTER_BYTES] = {0};
  size_t next = lexer->cursor.offset + 1;
  if (next >= lexer->length) return 0;
  size_t available = lexer->length - next;
  memcpy(text, lexer->source + next, available < 4 ? available : 4);
  *size = decode_character(text, point);
  return *text == '\\' || (*text != '\'' && *text && *size < available && lexer->source[next + *size] == '\'');
}

static void scan_character(Lexer *lexer, Token *token, unsigned point, size_t size) {
  token->kind = CHARACTER_LITERAL;
  advance(lexer);
  int valid = 1;
  if (lexer->current != '\\') {
    valid = (point != 0xFFFD || size == 3) && point >= ' ';
    while (size--) advance(lexer);
  } else {
    advance(lexer);
    static const char names[] = "nrt\"\\{}'", values[] = "\n\r\t\"\\{}'";
    const char *name = lexer->current > 0 ? strchr(names, lexer->current) : NULL;
    if (lexer->current == 'u') {
      valid = scan_unicode(lexer, &point);
    } else if (name) {
      point = (unsigned char)values[name - names];
      advance(lexer);
    } else {
      valid = 0;
    }
  }
  token->number = point;
  if (valid && lexer->current == '\'') advance(lexer);
  else valid = 0;
  finish(lexer, token);
  if (!valid) invalid(token, "C005", "Invalid character or unsupported escape");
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
  unsigned point;
  size_t size;
  if (label && at_character(lexer, &point, &size)) {
    scan_character(lexer, token, point, size);
    return;
  }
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
    invalid(token, "C007", "Expected a character or a loop label after apostrophe");
    return;
  } else if (isdigit(lexer->current)) {
    scan_number(lexer, token);
    return;
  } else if (lexer->current == '"' || lexer->current == '`') {
    token->kind = lexer->current == '"' ? STRING_LITERAL : LONG_STRING_LITERAL;
    token->text++;
    if (!scan_string(lexer, token, 0)) return;
    n = lexer->cursor.offset - token->span.offset - 2;
  } else {
    if (!lexer->current || !strchr("{}()[];,.*+-=!:<>?/%&|^~@", lexer->current)) {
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
    } else if (strchr("&|<", token->kind) && lexer->current == token->kind) {
      token->kind = token->kind == '&' ? AND : token->kind == '|' ? OR : SHIFT_LEFT;
      advance(lexer);
      if (token->kind == SHIFT_LEFT && lexer->current == '=') {
        token->kind = SHIFT_LEFT_ASSIGN;
        advance(lexer);
      }
    } else if (token->kind == '-' && lexer->current == '>') {
      token->kind = ARROW;
      advance(lexer);
    } else if (token->kind == '=' && lexer->current == '>') {
      token->kind = FAT_ARROW;
      advance(lexer);
    } else if (lexer->current == '=' && strchr("=!<>+-*/%&|^", token->kind)) {
      switch (token->kind) {
        case '+': token->kind = ADD_ASSIGN; break;
        case '-': token->kind = SUBTRACT_ASSIGN; break;
        case '*': token->kind = MULTIPLY_ASSIGN; break;
        case '/': token->kind = DIVIDE_ASSIGN; break;
        case '%': token->kind = REMAINDER_ASSIGN; break;
        case '&': token->kind = AND_ASSIGN; break;
        case '|': token->kind = OR_ASSIGN; break;
        case '^': token->kind = XOR_ASSIGN; break;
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
