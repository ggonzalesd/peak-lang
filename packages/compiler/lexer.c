#include "lexer.h"
#include <ctype.h>
#include <string.h>

static void read_char(Lexer *lexer) {
    lexer->current = fgetc(lexer->file);
}

void start_lexer(Lexer *lexer, FILE *file) {
    *lexer = (Lexer){ .file = file, .cursor = { .line = 1, .column = 1 } };
    read_char(lexer);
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
    token->text[0] = 0;
}

static void finish(Lexer *lexer, Token *token) {
    token->span.length = lexer->cursor.offset - token->span.offset;
}

int starts_script(const Token *first) {
    return first->kind == IDENTIFIER && !first->error_code &&
           (!strcmp(first->text, "from") || !strcmp(first->text, "let"));
}

void next_word(Lexer *lexer, Token *token) {
    begin(lexer, token);
    if (lexer->current == EOF) {
        if (ferror(lexer->file)) invalid(token, "C900", "Read error");
        return;
    }
    token->kind = STACK_WORD;
    size_t n = 0;
    while (lexer->current != EOF && !isspace(lexer->current)) {
        if (!lexer->current) {
            invalid(token, "C005", "Unexpected NUL byte");
            return;
        }
        if (n == 126) {
            invalid(token, "C301", "Word too long");
            return;
        }
        token->text[n++] = lexer->current;
        advance(lexer);
    }
    token->text[n] = 0;
    finish(lexer, token);
}

void next_token(Lexer *lexer, Token *token) {
    begin(lexer, token);
    if (lexer->current == EOF) {
        if (ferror(lexer->file)) invalid(token, "C900", "Read error");
        return;
    }
    size_t n = 0;
    if (isalpha(lexer->current) || lexer->current == '_') {
        token->kind = IDENTIFIER;
        while (isalnum(lexer->current) || lexer->current == '_') {
            if (n == 127) {
                invalid(token, "C002", "Identifier too long");
                return;
            }
            token->text[n++] = lexer->current;
            advance(lexer);
        }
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
            if (n == LIMIT) {
                invalid(token, "C901", "Program too large");
                return;
            }
            token->text[n++] = lexer->current;
            advance(lexer);
        }
        advance(lexer);
    } else {
        if (!lexer->current || !strchr("{}();,.*+-=!", lexer->current)) {
            invalid(token, "C006", "Unexpected character");
            return;
        }
        advance(lexer);
    }
    token->text[n] = 0;
    finish(lexer, token);
}
