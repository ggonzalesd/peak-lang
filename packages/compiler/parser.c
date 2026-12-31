#include "derive.h"
#include "internal.h"
#include "lexer.h"
#include "bytecode/text.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static Lexer lexer;
static Token current, lookahead;
static int pending;
static unsigned nesting, block_depth, shape_depth, annotation_depth;

// A struct name before a brace starts a literal. Other names leave the
// brace to the enclosing if, for, match or catch.
static const char **structs;
static size_t struct_count, struct_capacity;

static Expr *expression(unsigned precedence);
static TypeNode *annotation(void);
static Statement *statement(void);
static Block block(void);

static int peek_kind(void) {
  if (!pending) {
    next_token(&lexer, &lookahead);
    pending = 1;
  }
  return lookahead.kind;
}

static void advance(void) {
  if (pending) {
    current = lookahead;
    pending = 0;
  } else {
    next_token(&lexer, &current);
  }
  if (current.error_code) fail_at(current.span, current.error_code, "%s", current.message);
}

static int take(int kind) {
  if (current.kind != kind) return 0;
  advance();
  return 1;
}

static void expect(int kind) {
  if (!take(kind)) fail_at(current.span, "C100", "Expected '%c'", kind);
}

static int word(const char *name) {
  return token_is(&current, name);
}

static void keyword(const char *expected) {
  if (!word(expected)) fail_at(current.span, "C102", "Expected '%s'", expected);
  advance();
}

static const char *copy_text(void) {
  char *text = allocate(current.length + 1);
  memcpy(text, current.text, current.length);
  return text;
}

static Name take_name(void) {
  Name name = { .text = copy_text(), .span = current.span };
  advance();
  name.after = current.span;
  return name;
}

static Name identifier(void) {
  if (current.kind != IDENTIFIER) fail_at(current.span, "C101", "Expected an identifier");
  return take_name();
}

static void enter_block(void) {
  if (++block_depth > MAX_BLOCKS) fail_at(current.span, "C106", "Block nesting limit exceeded");
}

static int generic_name(void) {
  return word("Option") || word("Result");
}

static int struct_name(void) {
  if (word("Self")) return 1;
  for (size_t i = 0; i < struct_count; i++)
    if (word(structs[i])) return 1;
  return 0;
}

static void type_arguments(TypeNode *type) {
  if (++shape_depth > MAX_BLOCKS) fail_at(current.span, "C106", "Type nesting limit exceeded");
  expect('<');
  size_t capacity = 0;
  do APPEND(type->parameters, type->parameter_count, capacity, annotation());
  while (take(',') && current.kind != '>');
  expect('>');
  type->name.after = current.span;
  shape_depth--;
}

static TypeNode *named_node(void) {
  TypeNode *type = allocate(sizeof *type);
  type->name = identifier();
  if (current.kind == '<') type_arguments(type);
  return type;
}

// Names declared between < and >, as in <T: Show + Ordered, U>.
static TypeParameter type_parameter(void) {
  TypeParameter parameter = { .name = identifier() };
  size_t bounds = 0;
  if (take(':')) {
    do APPEND(parameter.bounds, parameter.bound_count, bounds, named_node());
    while (take('+'));
  }
  return parameter;
}

static TypeParameter *type_parameters(size_t *count) {
  TypeParameter *parameters = NULL;
  size_t capacity = 0;
  *count = 0;
  if (!take('<')) return NULL;
  do {
    TypeParameter parameter = type_parameter();
    APPEND(parameters, *count, capacity, parameter);
  } while (take(',') && current.kind != '>');
  expect('>');
  return parameters;
}

// True if type arguments start at the lookahead and go before one of the
// given tokens. Otherwise the < is a comparison.
static int generic_before(int first, int second, int third) {
  Token next;
  if (peek_kind() != '<' || !closes_types(lexer, &next)) return 0;
  return next.kind == first || next.kind == second || next.kind == third;
}

static TypeNode *simple_annotation(void) {
  TypeNode *type = allocate(sizeof *type);
  if (word("struct") && peek_kind() == '{') {
    if (++shape_depth > MAX_BLOCKS) fail_at(current.span, "C106", "Type nesting limit exceeded");
    type->kind = TYPE_SHAPE;
    type->name = take_name();
    expect('{');
    if (current.kind == '}') fail_at(current.span, "C255", "Expected at least one field");
    size_t capacity = 0;
    do {
      Member member = { .name = identifier() };
      expect(':');
      member.type = annotation();
      APPEND(type->members, type->member_count, capacity, member);
    } while (take(',') && current.kind != '}');
    expect('}');
    shape_depth--;
    return type;
  }
  if (word("fn") && peek_kind() == '(') {
    if (++shape_depth > MAX_BLOCKS) fail_at(current.span, "C106", "Type nesting limit exceeded");
    type->kind = TYPE_FUNCTION;
    type->name = take_name();
    advance();
    size_t capacity = 0;
    while (current.kind != ')') {
      APPEND(type->parameters, type->parameter_count, capacity, annotation());
      if (!take(',')) break;
    }
    expect(')');
    if (!take(ARROW)) fail_at(current.span, "C107", "Expected '->'");
    type->arguments[0] = annotation();
    if (take('!')) type->arguments[1] = annotation();
    type->name.after = current.span;
    shape_depth--;
    return type;
  }
  if (current.kind == '(') {
    if (++shape_depth > MAX_BLOCKS) fail_at(current.span, "C106", "Type nesting limit exceeded");
    type->kind = TYPE_TUPLE;
    type->name.span = current.span;
    advance();
    size_t capacity = 0;
    do {
      Member member = { .type = annotation() };
      // Parentheses separate the type of a function from the brackets of a list.
      if (!type->member_count && member.type->kind == TYPE_FUNCTION && take(')')) {
        shape_depth--;
        return member.type;
      }
      APPEND(type->members, type->member_count, capacity, member);
      if (type->member_count == 1 && current.kind != ',') fail_at(current.span, "C100", "Expected ','");
    } while (take(',') && current.kind != ')');
    if (type->member_count == 1) fail_at(current.span, "C213", "Expected a type");
    expect(')');
    type->name.after = current.span;
    shape_depth--;
    return type;
  }
  if (current.kind != IDENTIFIER) fail_at(current.span, "C213", "Expected a type");
  if (generic_name()) {
    if (++annotation_depth > MAX_TAGS) fail_at(current.span, "C238", "Enum nesting limit exceeded");
    int option = word("Option");
    type->kind = TYPE_FAMILY;
    type->name = take_name();
    expect('<');
    type->arguments[0] = annotation();
    if (!option) {
      expect(',');
      type->arguments[1] = annotation();
    }
    expect('>');
    type->name.after = current.span;
    annotation_depth--;
    return type;
  }
  int primitive = word("int") || word("void") || word("string") || word("bool") || word("IoError");
  type->name = take_name();
  if (current.kind == '<') type_arguments(type);
  // A function body can also start immediately after its return type.
  if (!primitive && current.kind == '{' && peek_kind() == IDENTIFIER && token_is(&lookahead, "readonly")) {
    advance();
    size_t capacity = 0;
    do {
      keyword("readonly");
      APPEND(type->frozen, type->frozen_count, capacity, identifier());
    } while (take(',') && current.kind != '}');
    expect('}');
  }
  return type;
}

// Lists and arrays add their brackets after the element type.
static TypeNode *annotation(void) {
  TypeNode *type = simple_annotation();
  for (unsigned depth = 0; current.kind == '['; depth++) {
    if (depth == MAX_BLOCKS) fail_at(current.span, "C106", "Type nesting limit exceeded");
    TypeNode *list = allocate(sizeof *list);
    list->kind = TYPE_LIST;
    list->name.span = type->name.span;
    list->arguments[0] = type;
    advance();
    if (current.kind == INTEGER_LITERAL) {
      if (!current.number || current.number > UINT32_MAX)
        fail_at(current.span, "C300", "An array needs between 1 and %u values", UINT32_MAX);
      list->length = current.number;
      advance();
    }
    expect(']');
    list->name.after = current.span;
    type = list;
  }
  return type;
}

static Expr *node(ExprKind kind, Expr *left) {
  Expr *result = allocate(sizeof *result);
  result->kind = kind;
  result->left = left;
  result->start = left ? left->start : current.span;
  result->mark = current.span;
  return result;
}

static void struct_fields(Expr *literal, int anonymous) {
  expect('{');
  if (anonymous && current.kind == '}') fail_at(current.span, "C255", "Expected at least one field");
  size_t capacity = 0;
  while (current.kind != '}') {
    FieldValue field = { .name = identifier() };
    expect(':');
    field.value = expression(0);
    APPEND(literal->fields, literal->field_count, capacity, field);
    if (!take(',')) break;
  }
  literal->close = current.span;
  expect('}');
}

static void optional_bindings(Pattern *pattern) {
  pattern->open = current.span;
  if (!take('(')) return;
  size_t capacity = 0;
  do APPEND(pattern->bindings, pattern->binding_count, capacity, identifier());
  while (take(','));
  expect(')');
}

static int statement_keyword(void) {
  return word("let") || word("const") || word("if") || word("loop") || word("for") || word("return") ||
         word("fail") || word("break") || word("continue") || current.kind == LABEL;
}

static Statement *expression_statement(Expr *value);

// A final expression without a semicolon becomes the value of the body.
static Body value_body(void) {
  Body body = { .start = current.span };
  if (!take('{')) {
    body.value = expression(0);
    return body;
  }
  enter_block();
  size_t capacity = 0;
  while (current.kind != '}' && !body.value) {
    Statement *next = NULL;
    if (statement_keyword()) {
      next = statement();
    } else {
      Expr *value = expression(0);
      if (current.kind == '}') body.value = value;
      else next = expression_statement(value);
    }
    if (next) APPEND(body.statements, body.count, capacity, next);
  }
  body.close = current.span;
  expect('}');
  block_depth--;
  return body;
}

static Expr *primary(void);
static Expr *unary(void);
static int at_number(void);

static int at_value(void) {
  return at_number() || current.kind == '-' || current.kind == CHARACTER_LITERAL || current.kind == STRING_LITERAL ||
         current.kind == LONG_STRING_LITERAL ||
         word("true") || word("false");
}

static Expr *pattern_value(void) {
  if (!at_value()) fail_at(current.span, "C246", "Expected a value such as 3, 'a' or \"text\"");
  Span start = current.span;
  Expr *value = current.kind == '-' ? unary() : primary();
  if (value->kind == EXPR_INTERPOLATION || value->kind == EXPR_UNARY)
    fail_at(start, "C246", "The value of an arm cannot need a calculation");
  return value;
}

static ValuePattern choice(void) {
  ValuePattern result = { .first = pattern_value() };
  if (current.kind == RANGE || current.kind == RANGE_INCLUSIVE) {
    result.inclusive = current.kind == RANGE_INCLUSIVE;
    advance();
    result.last = pattern_value();
  }
  return result;
}

static void variant_name(Pattern *pattern) {
  pattern->start = current.span;
  if (current.kind != '.') {
    if (current.kind != IDENTIFIER || peek_kind() != '.')
      fail_at(current.span, "C246", "Expected a variant such as .Name, a value such as 3 or _");
    pattern->qualifier = take_name();
  }
  expect('.');
  pattern->variant = identifier();
  optional_bindings(pattern);
}

static Expr *match(void) {
  Expr *result = node(EXPR_MATCH, NULL);
  advance();
  result->right = expression(0);
  expect('{');
  enter_block();
  size_t capacity = 0;
  while (current.kind != '}') {
    Arm arm = { .pattern = { .start = current.span } };
    if (result->arm_count && result->arms[result->arm_count - 1].pattern.rest)
      fail_at(current.span, "C247", "The arm '_' goes last");
    if (word("_") && peek_kind() == FAT_ARROW) {
      arm.pattern.rest = 1;
      advance();
      advance();
      arm.body = value_body();
      APPEND(result->arms, result->arm_count, capacity, arm);
      if (!take(',')) break;
      continue;
    }
    size_t first = result->arm_count;
    if (at_value()) {
      size_t choices = 0;
      do APPEND(arm.pattern.choices, arm.pattern.choice_count, choices, choice());
      while (take('|'));
      APPEND(result->arms, result->arm_count, capacity, arm);
    } else {
      // Each variant gets its own arm, with the same body.
      do {
        arm.pattern = (Pattern){0};
        variant_name(&arm.pattern);
        APPEND(result->arms, result->arm_count, capacity, arm);
      } while (take('|'));
    }
    if (!take(FAT_ARROW)) fail_at(current.span, "C110", "Expected '=>'");
    Body body = value_body();
    for (size_t i = first; i < result->arm_count; i++) result->arms[i].body = body;
    if (!take(',')) break;
  }
  result->close = current.span;
  expect('}');
  block_depth--;
  return result;
}

typedef struct {
  Lexer lexer;
  Token current, lookahead;
  int pending;
} Position;

static Expr *text_part(const Token *token, const char *text) {
  Expr *part = node(EXPR_TEXT, NULL);
  part->start = part->mark = part->after = token->span;
  part->text = text;
  return part;
}

// The lines of a text between backticks that starts with a line break. The
// spaces before the closing backtick are the margin that every line loses.
typedef struct {
  size_t start, end;  // Without the first and the last line break.
  const char *margin;
  size_t size;  // Characters of the margin.
} Lines;

static int is_space(char c) {
  return c == ' ' || c == '\t' || c == '\r';
}

static Lines text_lines(const Token *token) {
  const char *text = token->text;
  Lines lines = { .end = token->length };
  size_t first = 0, last = token->length;
  while (first < token->length && is_space(text[first])) first++;
  if (token->kind != LONG_STRING_LITERAL || first == token->length || text[first] != '\n') return lines;
  while (text[last - 1] != '\n') last--;
  lines.margin = text + last;
  lines.size = token->length - last;
  for (size_t i = last; i < token->length; i++) {
    if (is_space(text[i])) continue;
    Span closing = token->span;
    closing.offset += token->length + 1;
    closing.length = 1;
    for (size_t j = 0; j < token->length; j++) closing.line += text[j] == '\n';
    closing.column = lines.size + 1;
    fail_at(closing, "C105", "The closing ` goes on its own line. The spaces before it are the margin of the text");
  }
  lines.start = first + 1;
  lines.end = last - 1;
  if (lines.end > lines.start && text[lines.end - 1] == '\r') lines.end--;
  if (lines.end < lines.start) lines.end = lines.start;
  return lines;
}

// The position after the margin of the line that starts there.
static size_t skip_margin(const Token *token, const Lines *lines, size_t at, Span position) {
  size_t blank = at;
  while (blank < lines->end && is_space(token->text[blank])) blank++;
  if (lines->end - at >= lines->size && !memcmp(token->text + at, lines->margin, lines->size)) return at + lines->size;
  if (blank == lines->end || token->text[blank] == '\n') return blank;
  position.column += blank - at;
  position.offset += blank - at;
  position.length = 1;
  fail_at(position, "C105", "This line needs at least the margin of the closing `");
}

// Decode escapes and parse each expression at its place in the source.
static Expr *string_literal(void) {
  Token token = current;
  int is_long = token.kind == LONG_STRING_LITERAL;
  Lines lines = text_lines(&token);
  Expr *result = node(EXPR_INTERPOLATION, NULL);
  size_t capacity = 0;
  char *text = allocate(token.length + 1);
  size_t count = 0;
  // The place of the character at "from" in the source.
  Span place = token.span;
  place.offset++;
  place.column++;
  size_t from = 0;
  if (lines.margin) {
    place.offset += lines.start;
    place.line++;
    place.column = 1;
    from = skip_margin(&token, &lines, lines.start, place);
    place.offset += from - lines.start;
    place.column += from - lines.start;
  }
  for (size_t i = from; i < lines.end; i++) {
    char c = token.text[i];
    if (c == '\\') {
      c = token.text[++i];
      if (c == 'u') {
        char *end;
        count += encode_character(strtoul(token.text + i + 2, &end, 16), text + count);
        i = end - token.text;
        continue;
      }
      text[count++] = c == 'n' ? '\n' : c == 'r' ? '\r' : c == 't' ? '\t' : c;
      continue;
    }
    if (is_long && c == '\r' && token.text[i + 1] == '\n') continue;
    if (c == '\n') {
      text[count++] = c;
      place.offset += i + 1 - from;
      place.line++;
      place.column = 1;
      from = i + 1;
      if (lines.margin) {
        size_t next = skip_margin(&token, &lines, from, place);
        place.offset += next - from;
        place.column += next - from;
        from = next;
      }
      i = from - 1;
      continue;
    }
    if (is_long ? c != '$' || token.text[i + 1] != '{' : c != '{') {
      text[count++] = c;
      continue;
    }
    if (is_long) i++;
    if (count) APPEND(result->arguments, result->argument_count, capacity, text_part(&token, text));
    text = allocate(token.length + 1 - i);
    count = 0;
    Position saved = { lexer, current, lookahead, pending };
    Span start = place;
    start.offset += i + 1 - from;
    start.column += i + 1 - from;
    seek_lexer(&lexer, start);
    pending = 0;
    advance();
    APPEND(result->arguments, result->argument_count, capacity, expression(0));
    if (current.kind != '}' || current.span.offset > token.span.offset + token.length) fail_at(current.span, "C100", "Expected '}'");
    place = current.span;
    from = i = current.span.offset - token.span.offset - 1;
    lexer = saved.lexer;
    current = saved.current;
    lookahead = saved.lookahead;
    pending = saved.pending;
  }
  if (!result->argument_count) {
    result->kind = EXPR_TEXT;
    result->text = text;
  } else if (count) {
    APPEND(result->arguments, result->argument_count, capacity, text_part(&token, text));
  }
  advance();
  return result;
}

static Expr *number_literal(int negative) {
  int real = current.kind == FLOAT_LITERAL;
  Expr *result = node(real ? EXPR_FLOAT : EXPR_INTEGER, NULL);
  if (!real && negative && current.number > (uint64_t)INT64_MAX + 1)
    fail_at(current.span, "C003", "Integer out of range");
  result->number = current.number;
  result->negative = negative;
  result->real = negative ? -current.real : current.real;
  advance();
  return result;
}

static int at_number(void) {
  return current.kind == INTEGER_LITERAL || current.kind == FLOAT_LITERAL;
}

enum { POSTFIX_ONLY = 100 };

static Expr *unary(void) {
  Expr *result = node(EXPR_UNARY, NULL);
  result->operator = current.kind;
  advance();
  if (result->operator == '-' && at_number()) {
    Expr *number = number_literal(1);
    number->start = result->start;
    return number;
  }
  result->right = expression(POSTFIX_ONLY);
  return result;
}

static Expr *list_literal(void) {
  Expr *result = node(EXPR_LIST, NULL);
  advance();
  size_t capacity = 0;
  while (current.kind != ']') {
    APPEND(result->arguments, result->argument_count, capacity, expression(0));
    if (result->argument_count == 1 && take(';')) {
      result->kind = EXPR_FILL;
      result->right = expression(0);
      break;
    }
    if (!take(',')) break;
  }
  result->close = current.span;
  expect(']');
  return result;
}

// Finds "name =>", "(...) =>" and "(...) ->".
static int at_lambda(void) {
  if (current.kind == IDENTIFIER) return peek_kind() == FAT_ARROW;
  if (current.kind != '(') return 0;
  peek_kind();
  Lexer ahead = lexer;
  Token next = lookahead;
  for (unsigned depth = 1;; next_token(&ahead, &next)) {
    if (next.error_code || next.kind == EOF || next.kind == ';') return 0;
    depth += next.kind == '(';
    depth -= next.kind == ')';
    if (!depth) break;
  }
  next_token(&ahead, &next);
  return next.kind == FAT_ARROW || next.kind == ARROW;
}

static Expr *lambda(void) {
  Expr *result = node(EXPR_LAMBDA, NULL);
  LambdaNode *function = result->lambda = allocate(sizeof *function);
  if (take('(')) {
    size_t capacity = 0;
    while (current.kind != ')') {
      Parameter parameter = { .name = identifier() };
      if (take(':')) parameter.type = annotation();
      APPEND(function->parameters, function->parameter_count, capacity, parameter);
      if (!take(',')) break;
    }
    expect(')');
    if (take(ARROW)) {
      function->result = annotation();
      if (take('!')) function->error = annotation();
    }
  } else {
    function->parameters = allocate(sizeof *function->parameters);
    function->parameters[function->parameter_count++].name = take_name();
  }
  result->mark = current.span;
  if (!take(FAT_ARROW)) fail_at(current.span, "C110", "Expected '=>'");
  result->body = value_body();
  result->after = current.span;
  return result;
}

static Expr *primary(void) {
  if (current.kind == '(') {
    Expr *tuple = node(EXPR_TUPLE, NULL);
    advance();
    Expr *inner = expression(0);
    if (current.kind == ',') {
      size_t capacity = 0;
      APPEND(tuple->arguments, tuple->argument_count, capacity, inner);
      while (take(',') && (current.kind != ')' || tuple->argument_count == 1))
        APPEND(tuple->arguments, tuple->argument_count, capacity, expression(0));
      inner = tuple;
    }
    expect(')');
    inner->after = current.span;
    return inner;
  }
  Expr *result;
  if (current.kind == STRING_LITERAL || current.kind == LONG_STRING_LITERAL) {
    result = string_literal();
  } else if (current.kind == '[') {
    result = list_literal();
  } else if (at_number()) {
    result = number_literal(0);
  } else if (current.kind == CHARACTER_LITERAL) {
    result = node(EXPR_CHARACTER, NULL);
    result->number = current.number;
    advance();
  } else if (current.kind == '-' || current.kind == '!' || current.kind == '~') {
    result = unary();
  } else if (current.kind == LABEL) {
    fail_at(current.span, "C005", "A char holds one character. Write text with double quotes");
  } else if (current.kind != IDENTIFIER) {
    fail_at(current.span, "C104", "Expected an expression");
  } else if (word("match")) {
    result = match();
  } else if (word("struct") && peek_kind() == '{') {
    result = node(EXPR_STRUCT, NULL);
    advance();
    struct_fields(result, 1);
  } else if (word("mock") && peek_kind() == IDENTIFIER) {
    result = node(EXPR_MOCK, NULL);
    advance();
    result->type = named_node();
    struct_fields(result, 0);
  } else if (struct_name() && (peek_kind() == '{' || generic_before('{', '{', '{'))) {
    result = node(EXPR_STRUCT, NULL);
    if (peek_kind() == '<') result->type = named_node();
    result->name = result->type ? result->type->name : take_name();
    struct_fields(result, 0);
  } else if (word("true") || word("false")) {
    result = node(EXPR_BOOLEAN, NULL);
    result->number = word("true");
    advance();
  } else if (generic_name() && peek_kind() == '<') {
    result = node(EXPR_TYPE, NULL);
    result->type = annotation();
  } else {
    result = node(EXPR_NAME, NULL);
    if (generic_before('(', '.', '.')) result->type = named_node();
    result->name = result->type ? result->type->name : take_name();
    if (current.kind == LONG_STRING_LITERAL) fail_at(result->start, "C104", "A tag before a text, as in sql`...`, does not exist yet");
  }
  result->after = current.span;
  return result;
}

static unsigned rank(int kind) {
  switch (kind) {
    case '*': case '/': case '%': return 9;
    case '+': case '-': return 8;
    case SHIFT_LEFT: case SHIFT_RIGHT: return 7;
    case '&': return 6;
    case '^': return 5;
    case '|': return 4;
    case EQUAL: case DIFFERENT: case LESS_EQUAL: case GREATER_EQUAL: case '<': case '>': return 3;
    case AND: return 2;
    case OR: return 1;
    default: return 0;
  }
}

// Join adjacent characters of >> and >>= where a type cannot appear.
static void join_shift(void) {
  if (current.kind != '>') return;
  int next = peek_kind();
  if ((next != '>' && next != GREATER_EQUAL) || lookahead.span.offset != current.span.offset + 1) return;
  Span span = current.span;
  advance();
  current.kind = next == '>' ? SHIFT_RIGHT : SHIFT_RIGHT_ASSIGN;
  span.length += current.span.length;
  current.span = span;
}

// The position in value.0 becomes a three digit name. The lexer reads the
// end of value.0.1 as one float, so split it.
static Expr *tuple_member(Expr *left, Span mark) {
  Token token = current;
  const char *point = token.kind == FLOAT_LITERAL ? memchr(token.text, '.', token.span.length) : NULL;
  size_t split = point ? (size_t)(point - token.text) : token.span.length;
  for (size_t i = 0; i < token.span.length; i++)
    if (i != split && (token.text[i] < '0' || token.text[i] > '9'))
      fail_at(token.span, "C101", "Expected a tuple position");
  advance();
  for (size_t start = 0; start < token.span.length; start = split + 1, split = token.span.length) {
    unsigned long index = strtoul(token.text + start, NULL, 10);
    char *name = allocate(24);
    snprintf(name, 24, "%03lu", index);
    Expr *next = node(EXPR_MEMBER, left);
    next->mark = mark;
    next->name = (Name){ .text = name, .span = token.span, .after = current.span };
    next->after = current.span;
    left = next;
  }
  return left;
}

static Expr *argument(void) {
  if (current.kind != IDENTIFIER || peek_kind() != ':') return expression(0);
  Expr *result = node(EXPR_NAMED, NULL);
  result->name = take_name();
  expect(':');
  result->right = expression(0);
  result->after = result->right->after;
  return result;
}

static Expr *expression(unsigned precedence) {
  if (nesting++ > 128) fail_at(current.span, "C105", "Expression nesting limit exceeded");
  if (at_lambda()) {
    // Its body takes the rest of the expression.
    Expr *function = lambda();
    nesting--;
    return function;
  }
  Expr *left = primary();
  for (;;) {
    Expr *next;
    join_shift();
    if (current.kind == '.') {
      next = node(EXPR_MEMBER, left);
      advance();
      if (at_number()) {
        left = tuple_member(left, next->mark);
        continue;
      }
      if (word("await")) {
        next->kind = EXPR_AWAIT;
        advance();
      } else {
        if (current.kind == IDENTIFIER && generic_before('(', '(', '(')) next->type = named_node();
        next->name = next->type ? next->type->name : identifier();
      }
    } else if (current.kind == '[') {
      next = node(EXPR_INDEX, left);
      advance();
      next->right = expression(0);
      expect(']');
    } else if (current.kind == '(') {
      next = node(EXPR_CALL, left);
      advance();
      size_t capacity = 0;
      if (current.kind != ')') {
        do APPEND(next->arguments, next->argument_count, capacity, argument());
        while (take(','));
      }
      next->close = current.span;
      expect(')');
    } else if (current.kind == '!' || current.kind == '?') {
      next = node(current.kind == '!' ? EXPR_UNWRAP : EXPR_PROPAGATE, left);
      advance();
    } else if (!precedence && word("catch")) {
      next = node(EXPR_CATCH, left);
      advance();
      if (!word("struct") && !struct_name() && current.kind == IDENTIFIER && peek_kind() == '{') {
        next->name = take_name();
        next->body = value_body();
      } else if (current.kind == '{') {
        next->body = value_body();
      } else {
        next->body = (Body){ .start = current.span, .value = expression(0) };
      }
    } else {
      unsigned next_rank = rank(current.kind);
      if (next_rank <= precedence) break;
      next = node(EXPR_BINARY, left);
      next->operator = current.kind;
      advance();
      next->right = expression(next_rank);
    }
    next->after = current.span;
    left = next;
  }
  nesting--;
  return left;
}

static void transfer(Statement *result) {
  if (!word("move") || peek_kind() != IDENTIFIER) {
    result->value = expression(0);
    return;
  }
  advance();
  result->moved = take_name();
  if (current.kind != ';') fail_at(current.span, "C281", "A move must transfer a whole binding");
}

static Pattern *variant_pattern(void) {
  Pattern *pattern = allocate(sizeof *pattern);
  pattern->start = current.span;
  if (current.kind != IDENTIFIER) fail_at(current.span, "C215", "Expected an enum variant");
  pattern->variant = take_name();
  if (take('.')) {
    pattern->qualifier = pattern->variant;
    pattern->variant = identifier();
  }
  optional_bindings(pattern);
  expect('=');
  return pattern;
}

static void conditional(Statement *result) {
  if (word("let")) {
    advance();
    result->pattern = variant_pattern();
  }
  result->value = expression(0);
  result->body = block();
  if (!word("else")) return;
  advance();
  if (!word("if")) {
    result->otherwise = block();
    return;
  }
  Statement *nested = allocate(sizeof *nested);
  *nested = (Statement){ .kind = STATEMENT_IF, .start = current.span };
  enter_block();
  advance();
  conditional(nested);
  block_depth--;
  result->otherwise.statements = allocate(sizeof(Statement *));
  result->otherwise.statements[0] = nested;
  result->otherwise.count = 1;
}

// Finds "name in" and "(name, name) in". Other loops have a condition.
static int at_each(void) {
  Token next;
  if (current.kind == IDENTIFIER) return peek_kind() == IDENTIFIER && token_is(&lookahead, "in");
  if (current.kind != '(' || peek_kind() != IDENTIFIER) return 0;
  Lexer ahead = lexer;
  do {
    next_token(&ahead, &next);
    if (next.kind == ')') {
      next_token(&ahead, &next);
      return token_is(&next, "in");
    }
    if (next.kind != ',') return 0;
    next_token(&ahead, &next);
  } while (next.kind == IDENTIFIER);
  return 0;
}

static void tuple_names(Statement *result) {
  size_t capacity = 0;
  do APPEND(result->names, result->name_count, capacity, identifier());
  while (take(','));
  expect(')');
}

static void each(Statement *result) {
  result->kind = STATEMENT_EACH;
  if (take('(')) tuple_names(result);
  else result->index = take_name();
  advance();
  result->value = expression(0);
  if (current.kind != RANGE && current.kind != RANGE_INCLUSIVE) {
    if (current.kind != '{') fail_at(current.span, "C108", "Expected '..' or '..='");
    return;
  }
  if (result->name_count) fail_at(current.span, "C108", "A range gives one value, not a tuple");
  result->kind = STATEMENT_RANGE;
  result->inclusive = current.kind == RANGE_INCLUSIVE;
  advance();
  result->end = expression(0);
}

static void repetition(Statement *result) {
  if (current.kind == LABEL) {
    result->name = take_name();
    expect(':');
    if (!word("loop") && !word("for")) fail_at(current.span, "C109", "Expected 'for' or 'loop' after label");
  }
  result->kind = word("loop") ? STATEMENT_LOOP : STATEMENT_WHILE;
  advance();
  if (result->kind == STATEMENT_WHILE) {
    if (at_each()) each(result);
    else result->value = expression(0);
  }
  result->body = block();
}

static int assignment_operator(void) {
  switch (current.kind) {
    case ADD_ASSIGN: return '+';
    case SUBTRACT_ASSIGN: return '-';
    case MULTIPLY_ASSIGN: return '*';
    case DIVIDE_ASSIGN: return '/';
    case REMAINDER_ASSIGN: return '%';
    case AND_ASSIGN: return '&';
    case OR_ASSIGN: return '|';
    case XOR_ASSIGN: return '^';
    case SHIFT_LEFT_ASSIGN: return SHIFT_LEFT;
    case SHIFT_RIGHT_ASSIGN: return SHIFT_RIGHT;
    default: return 0;
  }
}

static Statement *expression_statement(Expr *value) {
  Statement *result = allocate(sizeof *result);
  result->start = value->start;
  result->mark = current.span;
  result->operator = assignment_operator();
  if (result->operator || current.kind == '=') {
    result->kind = STATEMENT_ASSIGN;
    result->target = value;
    advance();
    if (result->operator) result->value = expression(0);
    else transfer(result);
  } else {
    result->kind = STATEMENT_EXPRESSION;
    result->value = value;
    // A match ends with a brace like the other control statements.
    if (value->kind == EXPR_MATCH && current.kind != ';') return result;
  }
  expect(';');
  return result;
}

// "test" and "describe" are normal names unless a string follows, perhaps
// after a modifier and its arguments.
static int at_test(void) {
  if (!word("test") && !word("describe")) return 0;
  if (peek_kind() == STRING_LITERAL) return 1;
  if (lookahead.kind != '.') return 0;
  Lexer ahead = lexer;
  Token next;
  for (next.kind = '.'; next.kind == '.';) {
    next_token(&ahead, &next);
    if (next.kind != IDENTIFIER) return 0;
    next_token(&ahead, &next);
    for (unsigned depth = 0; next.kind == '(' || depth;) {
      if (next.error_code || next.kind == EOF) return 0;
      depth += next.kind == '(';
      depth -= next.kind == ')';
      next_token(&ahead, &next);
      if (!depth) break;
    }
  }
  return next.kind == STRING_LITERAL;
}

// assert.stops("message") { } and assert.prints("text") { }.
static int at_block_assert(void) {
  if (!word("assert") || peek_kind() != '.') return 0;
  Lexer ahead = lexer;
  Token next;
  next_token(&ahead, &next);
  if (next.kind != IDENTIFIER) return 0;
  next_token(&ahead, &next);
  if (next.kind != '(') return 0;
  for (unsigned depth = 1; depth;) {
    next_token(&ahead, &next);
    if (next.error_code || next.kind == EOF) return 0;
    depth += next.kind == '(';
    depth -= next.kind == ')';
  }
  next_token(&ahead, &next);
  return next.kind == '{';
}

static Statement *simple_statement(void) {
  Statement *result = allocate(sizeof *result);
  result->start = current.span;
  if (word("import") && peek_kind() == '{')
    fail_at(current.span, "C207", "Write imports as from \"module\" import { name };");
  if (at_test()) fail_at(current.span, "C327", "A test goes at the top level or inside a describe");
  if (current.kind == LABEL || word("for") || word("loop")) {
    repetition(result);
    return result;
  }
  if (at_block_assert()) {
    result->kind = STATEMENT_EXPECT;
    result->value = expression(0);
    result->body = block();
    return result;
  }
  if (word("if")) {
    advance();
    result->kind = STATEMENT_IF;
    conditional(result);
    return result;
  }
  if (word("break") || word("continue")) {
    result->kind = word("break") ? STATEMENT_BREAK : STATEMENT_CONTINUE;
    advance();
    if (current.kind == LABEL) result->name = take_name();
  } else if (word("return") || word("fail")) {
    result->kind = word("fail") ? STATEMENT_FAIL : STATEMENT_RETURN;
    advance();
    if (current.kind != ';') transfer(result);
    else if (result->kind == STATEMENT_FAIL) fail_at(current.span, "C104", "Expected an expression");
  } else if (word("let") || word("const")) {
    result->constant = word("const");
    advance();
    result->kind = STATEMENT_LET;
    if (take('(')) tuple_names(result);
    else result->name = identifier();
    if (take(':')) result->type = annotation();
    expect('=');
    transfer(result);
  } else {
    return expression_statement(expression(0));
  }
  expect(';');
  return result;
}

static Statement *statement(void) {
  // Block depth already limits statements nested inside expressions.
  unsigned saved = nesting;
  nesting = 0;
  Statement *result = simple_statement();
  nesting = saved;
  return result;
}

static Block block(void) {
  Block result = {0};
  size_t capacity = 0;
  expect('{');
  enter_block();
  while (!take('}')) {
    if (current.kind == EOF) fail_at(current.span, "C100", "Expected '}'");
    APPEND(result.statements, result.count, capacity, statement());
  }
  block_depth--;
  return result;
}

static const char *plain_text(const char *expected) {
  Expr *text = current.kind == STRING_LITERAL ? string_literal() : NULL;
  if (!text || text->kind != EXPR_TEXT) fail_at(text ? text->start : current.span, "C327", "Expected %s", expected);
  return text->text;
}

static void test_modifier(TestNode *test) {
  Name name = identifier();
  if (test->kind == TEST_GROUP) fail_at(name.span, "C327", "A describe has no modifiers. Add them to its tests");
  if (!strcmp(name.text, "timeout")) {
    expect('(');
    if (current.kind != INTEGER_LITERAL || !current.number || current.number > INT32_MAX)
      fail_at(current.span, "C327", "Expected the time in milliseconds");
    test->timeout = current.number;
    advance();
    expect(')');
    return;
  }
  if (test->kind != TEST_NORMAL || test->condition) fail_at(name.span, "C327", "Only .timeout goes with another modifier");
  static const char *const names[] = { [TEST_SKIP] = "skip", [TEST_ONLY] = "only", [TEST_TODO] = "todo", [TEST_FAILING] = "failing" };
  for (TestKind kind = TEST_SKIP; kind <= TEST_FAILING; kind++)
    if (!strcmp(name.text, names[kind])) test->kind = kind;
  if (test->kind == TEST_SKIP) {
    if (!take('(')) return;
    test->reason = plain_text("the reason as plain text");
    expect(')');
  } else if (!strcmp(name.text, "skip_if")) {
    expect('(');
    test->condition = expression(0);
    if (take(',')) test->reason = plain_text("the reason as plain text");
    expect(')');
  } else if (test->kind == TEST_NORMAL) {
    fail_at(name.span, "C327", "Unknown modifier '%s'. Use skip, skip_if, only, todo, failing or timeout", name.text);
  }
}

static Statement *test_statement(void) {
  Statement *result = allocate(sizeof *result);
  TestNode *test = allocate(sizeof *test);
  *result = (Statement){ .kind = STATEMENT_TEST, .start = current.span, .test = test };
  if (word("describe")) test->kind = TEST_GROUP;
  advance();
  while (take('.')) test_modifier(test);
  Span start = current.span;
  if (current.kind != STRING_LITERAL) fail_at(start, "C327", "Expected the name of the test");
  test->name = copy_text();
  test->title = string_literal();
  if (test->title->kind == EXPR_TEXT) test->name = test->title->text;
  if (!*test->name) fail_at(start, "C327", "Expected the name of the test");
  if (test->kind != TEST_TODO && test->kind != TEST_GROUP) {
    if (word("stops")) {
      advance();
      test->stops = plain_text("the error message as plain text");
    }
    if (word("for")) {
      test->cases = allocate(sizeof *test->cases);
      test->cases->start = current.span;
      advance();
      if (!at_each()) fail_at(current.span, "C327", "Write the cases as for name in list");
      each(test->cases);
      test->cases->tested = result;
    }
  }
  if (test->title->kind != EXPR_TEXT && !test->cases)
    fail_at(start, "C327", "Only the name of a test with 'for' can have values");
  if (test->kind == TEST_TODO) {
    expect(';');
    return result;
  }
  if (test->kind != TEST_GROUP) {
    result->body = block();
    return result;
  }
  size_t capacity = 0;
  expect('{');
  enter_block();
  while (!take('}')) {
    if (current.kind == EOF) fail_at(current.span, "C100", "Expected '}'");
    APPEND(result->body.statements, result->body.count, capacity, at_test() ? test_statement() : statement());
  }
  block_depth--;
  return result;
}

typedef enum { DEFAULT_ACCESS, PUBLIC_ACCESS, PRIVATE_ACCESS } Access;

static Access access_modifier(void) {
  if ((!word("private") && !word("public")) || peek_kind() == ':') return DEFAULT_ACCESS;
  Access access = word("private") ? PRIVATE_ACCESS : PUBLIC_ACCESS;
  advance();
  return access;
}

static const char *member_label(const Member *member) {
  return member->label ? member->label : member->name.text;
}

static void keyword_name(const char *name) {
  if (!word(name)) fail_at(current.span, "C332", "Unknown attribute. Here only @%s is possible", name);
  advance();
}

static void type_definition(Item *item) {
  item->kind = ITEM_TYPE;
  item->record = word("struct");
  advance();
  item->name = identifier();
  item->generics = type_parameters(&item->generic_count);
  expect('{');
  size_t capacity = 0;
  do {
    Member member = {0};
    if (take('@')) {
      keyword_name("name");
      expect('(');
      Span start = current.span;
      member.label = plain_text("the name as plain text");
      for (size_t i = 0; i < item->member_count; i++)
        if (!strcmp(member_label(&item->members[i]), member.label)) fail_at(start, "C332", "Another field has the name '%s'", member.label);
      expect(')');
    }
    Access access = item->record ? access_modifier() : DEFAULT_ACCESS;
    if (item->record && word("readonly") && peek_kind() != ':') {
      member.readonly = 1;
      advance();
      if (access == DEFAULT_ACCESS) access = access_modifier();
    }
    member.is_private = access == PRIVATE_ACCESS;
    member.name = identifier();
    if (item->record) {
      expect(':');
      member.type = annotation();
    } else if (take('(')) {
      size_t types = 0;
      do APPEND(member.payload, member.payload_count, types, annotation());
      while (take(','));
      expect(')');
    }
    for (size_t i = 0; !member.label && i < item->member_count; i++)
      if (item->members[i].label && !strcmp(item->members[i].label, member.name.text))
        fail_at(member.name.span, "C332", "Another field has the name '%s'", member.name.text);
    APPEND(item->members, item->member_count, capacity, member);
  } while (take(',') && current.kind != '}');
  expect('}');
}

// Each call without the argument calls this function to get its value.
static FunctionNode *default_value(const FunctionNode *function, const Parameter *parameter) {
  FunctionNode *result = allocate(sizeof *result);
  size_t size = strlen(parameter->name.text) + strlen(function->name.text) + 5;
  char *name = allocate(size);
  snprintf(name, size, "%s of %s", parameter->name.text, function->name.text);
  *result = (FunctionNode){ .name = parameter->name, .owner = function->owner, .is_static = 1, .is_default = 1, .first = current.span,
                            .generics = function->generics, .generic_count = function->generic_count, .result = parameter->type };
  result->name.text = name;
  Statement *value = allocate(sizeof *value);
  *value = (Statement){ .kind = STATEMENT_RETURN, .start = current.span };
  value->value = expression(0);
  result->body.statements = allocate(sizeof *result->body.statements);
  result->body.statements[result->body.count++] = value;
  result->after = current.span;
  return result;
}

static FunctionNode *function(Name owner, int is_static, int is_private, int is_native, int in_interface) {
  FunctionNode *result = allocate(sizeof *result);
  *result = (FunctionNode){ .owner = owner, .is_static = is_static, .is_private = is_private, .is_native = is_native };
  result->name = identifier();
  result->generics = type_parameters(&result->generic_count);
  expect('(');
  result->first = current.span;
  size_t capacity = 0;
  if (!take(')')) {
    do {
      Parameter parameter = {0};
      int receiver = word("this");
      parameter.name = identifier();
      if (receiver && owner.text && !is_static && !result->parameter_count && current.kind == ':')
        fail_at(current.span, "C262", "The type of 'this' is inferred from impl");
      if (!receiver || current.kind == ':') {
        expect(':');
        parameter.type = annotation();
        if (in_interface && current.kind == '=')
          fail_at(current.span, "C331", "The method of an interface cannot have default values. Write them in each impl");
        if (take('=')) parameter.fallback = default_value(result, &parameter);
        else if (result->parameter_count && result->parameters[result->parameter_count - 1].fallback)
          fail_at(parameter.name.span, "C331", "'%s' also needs a default value, because it goes after one that has it", parameter.name.text);
      }
      APPEND(result->parameters, result->parameter_count, capacity, parameter);
    } while (take(','));
    expect(')');
  }
  if (!take(ARROW)) fail_at(current.span, "C107", "Expected '->'");
  result->result = annotation();
  if (take('!')) result->error = annotation();
  if (in_interface && take(';')) result->is_required = 1;
  else if (is_native) expect(';');
  else result->body = block();
  result->after = current.span;
  return result;
}

static void imported_names(Item *item) {
  expect('{');
  size_t capacity = 0, locals = 0, count = 0;
  do {
    Name name = identifier(), local = name;
    if (word("as")) {
      advance();
      local = identifier();
    }
    APPEND(item->names, item->name_count, capacity, name);
    APPEND(item->locals, count, locals, local);
  } while (take(',') && current.kind != '}');
  expect('}');
}

static void module_path(Item *item) {
  keyword("from");
  if (current.kind != STRING_LITERAL) fail_at(current.span, "C103", "Invalid module path");
  item->name = take_name();
}

static void import_names(Item *item) {
  item->kind = ITEM_IMPORT;
  if (item->exported) {
    imported_names(item);
    module_path(item);
  } else {
    module_path(item);
    keyword("import");
    imported_names(item);
  }
  expect(';');
}

static void begin(const char *source, size_t length, unsigned file) {
  pending = 0;
  start_lexer(&lexer, source, length);
  lexer.cursor.file = file;
}

// Like advance, but leaves the errors for the parser.
static int scan(void) {
  next_token(&lexer, &current);
  return !current.error_code && current.kind != EOF;
}

static Name scanned_name(void) {
  return (Name){ .text = copy_text(), .span = current.span };
}

Item *scan_imports(const char *source, size_t length, unsigned file, size_t *count) {
  Item *items = NULL;
  size_t capacity = 0;
  *count = 0;
  begin(source, length, file);
  int more = scan(), derived = 0;
  while (more) {
    int from = word("from"), attribute = current.kind == '@';
    more = scan();
    if (attribute && word("derive") && !derived) {
      derived = 1;
      Item item = derive_import();
      APPEND(items, *count, capacity, item);
    }
    if (!from || !more || current.kind != STRING_LITERAL) continue;
    Item item = { .name = scanned_name() };
    more = scan() && word("import") && scan() && current.kind == '{' && scan();
    size_t names = 0, locals = 0, local_count = 0;
    while (more && current.kind == IDENTIFIER) {
      Name name = scanned_name(), local = name;
      more = scan();
      if (more && word("as") && (more = scan())) {
        local = scanned_name();
        more = scan();
      }
      APPEND(item.names, item.name_count, names, name);
      APPEND(item.locals, local_count, locals, local);
      if (more && current.kind == ',') more = scan();
    }
    APPEND(items, *count, capacity, item);
    more = !current.error_code && current.kind != EOF;
  }
  return items;
}

// Struct and alias names must be known before parsing their first use.
static void find_structs(const char *source, size_t length, unsigned file) {
  int after_struct = 0;
  begin(source, length, file);
  while (scan()) {
    if (after_struct && current.kind == IDENTIFIER) APPEND(structs, struct_count, struct_capacity, copy_text());
    after_struct = word("struct") || word("type");
  }
}

static int export_modifier(void) {
  if (!word("export") || (peek_kind() != IDENTIFIER && lookahead.kind != '{')) return 0;
  advance();
  static const char *const words[] = { "fn", "struct", "enum", "type", "let", "const", "native", "interface" };
  for (size_t i = 0; i < sizeof words / sizeof *words; i++)
    if (word(words[i])) return 1;
  if (current.kind == '{') return 1;
  if (word("impl")) fail_at(current.span, "C312", "Export the type. Its methods go with it");
  fail_at(current.span, "C312", "Expected fn, struct, enum, interface, type, let, const or { after 'export'");
}

static void interface_definition(Item *item) {
  item->kind = ITEM_INTERFACE;
  advance();
  item->name = take_name();
  item->generics = type_parameters(&item->generic_count);
  expect('{');
  size_t capacity = 0;
  while (!take('}')) {
    int is_static = word("static");
    if (is_static) advance();
    keyword("fn");
    APPEND(item->methods, item->method_count, capacity, function(item->name, is_static, 0, 0, 1));
  }
}

// Reads "impl Type" or "impl Interface for Type".
static void impl_header(Item *item) {
  static const char message[] = "Expected a struct or an enum after 'impl'";
  item->kind = ITEM_IMPL;
  if (current.kind != IDENTIFIER) fail_at(current.span, "C258", message);
  Name name = take_name();
  Token next = current;
  // The lexer is after the < because nothing has looked ahead yet.
  if ((current.kind != '<' || closes_types(lexer, &next)) && token_is(&next, "for")) {
    item->type = allocate(sizeof *item->type);
    item->type->name = name;
    if (current.kind == '<') type_arguments(item->type);
    advance();
    int limited = current.kind == '(';
    if (current.kind != IDENTIFIER && !limited)
      fail_at(current.span, "C258", "Expected a struct, an enum, a list or a basic type after 'for'");
    if (limited || peek_kind() == '[') {
      // T[] or (T: Interface)[].
      item->list = 1;
      item->name.span = current.span;
      if (limited) advance();
      TypeParameter parameter = type_parameter();
      if (limited) expect(')');
      item->name.after = current.span;
      expect('[');
      if (current.kind != ']') fail_at(current.span, "C258", "Arrays cannot implement interfaces, only lists such as T[]");
      advance();
      size_t capacity = 0;
      APPEND(item->generics, item->generic_count, capacity, parameter);
      char *text = allocate(strlen(parameter.name.text) + 3);
      sprintf(text, "%s[]", parameter.name.text);
      item->name.text = text;
      return;
    }
    name = take_name();
  }
  item->name = name;
  item->generics = type_parameters(&item->generic_count);
}

Script *parse(const char *source, size_t length, unsigned file, const char **imported, size_t imported_count) {
  Script *script = allocate(sizeof *script);
  size_t capacity = 0;
  nesting = block_depth = shape_depth = annotation_depth = 0;
  structs = imported;
  struct_count = struct_capacity = imported_count;
  find_structs(source, length, file);
  begin(source, length, file);
  advance();
  int derived = 0;
  while (current.kind != EOF) {
    Span derives[2];
    int derive_count = 0;
    Derive interfaces[2];
    if (take('@')) {
      keyword_name("derive");
      expect('(');
      do {
        if (!word("Encode") && !word("Decode")) fail_at(current.span, "C332", "@derive can write Encode and Decode");
        Derive interface = word("Encode") ? DERIVE_ENCODE : DERIVE_DECODE;
        if (derive_count == 2 || (derive_count && interfaces[0] == interface)) fail_at(current.span, "C332", "Repeated interface in @derive");
        interfaces[derive_count] = interface;
        derives[derive_count++] = current.span;
        advance();
      } while (take(','));
      expect(')');
      if (!word("struct") && !word("enum") && !word("export")) fail_at(current.span, "C332", "@derive goes before a struct or an enum");
    }
    Item item = { .start = current.span, .exported = export_modifier() };
    if (derive_count && !word("struct") && !word("enum")) fail_at(current.span, "C332", "@derive goes before a struct or an enum");
    if ((item.exported && current.kind == '{') || (word("from") && peek_kind() == STRING_LITERAL)) {
      import_names(&item);
    } else if (word("enum") || word("struct")) {
      type_definition(&item);
      for (int i = 0; i < derive_count; i++) {
        Item written[2];
        derive(&item, interfaces[i], derives[i], written);
        for (int j = 0; j < 2; j++) APPEND(script->items, script->count, capacity, written[j]);
      }
      derived |= derive_count;
    } else if (word("type") && peek_kind() == IDENTIFIER) {
      item.kind = ITEM_ALIAS;
      advance();
      item.name = take_name();
      item.generics = type_parameters(&item.generic_count);
      expect('=');
      item.type = annotation();
      expect(';');
    } else if (word("interface") && peek_kind() == IDENTIFIER) {
      interface_definition(&item);
    } else if (word("fn")) {
      advance();
      item.kind = ITEM_FUNCTION;
      item.function = function((Name){0}, 0, 0, 0, 0);
    } else if (word("native") && peek_kind() == IDENTIFIER) {
      advance();
      keyword("fn");
      item.kind = ITEM_FUNCTION;
      item.function = function((Name){0}, 0, 0, 1, 0);
    } else if (word("impl")) {
      advance();
      impl_header(&item);
      APPEND(script->items, script->count, capacity, item);
      expect('{');
      while (!take('}')) {
        Item method = { .kind = ITEM_FUNCTION, .start = current.span };
        if (item.type && word("private")) fail_at(current.span, "C322", "The methods of an interface are public");
        Access access = access_modifier();
        int is_static = word("static");
        if (is_static) advance();
        keyword("fn");
        method.function = function(item.name, is_static, access == PRIVATE_ACCESS, 0, 0);
        APPEND(script->items, script->count, capacity, method);
      }
      continue;
    } else {
      item.kind = ITEM_STATEMENT;
      item.statement = !item.exported && at_test() ? test_statement() : statement();
      item.statement->exported = item.exported;
    }
    APPEND(script->items, script->count, capacity, item);
  }
  if (derived) {
    Item item = derive_import();
    APPEND(script->items, script->count, capacity, item);
  }
  return script;
}
