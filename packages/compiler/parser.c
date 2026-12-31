#include "internal.h"
#include "lexer.h"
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

static TypeNode *annotation(void) {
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
  int primitive = word("int") || word("string") || word("bool") || word("IoError");
  type->name = take_name();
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

static void optional_binding(Pattern *pattern) {
  pattern->open = current.span;
  if (!take('(')) return;
  pattern->binding = identifier();
  expect(')');
}

static int output_target(void) {
  return word("console") || word("stdout") || word("stderr");
}

static int starts_statement(void) {
  return word("let") || word("if") || word("loop") || word("for") || word("return") || word("fail") ||
         word("break") || word("continue") || current.kind == LABEL || (output_target() && peek_kind() == '.');
}

static Body arm_body(void) {
  Body body = { .start = current.span };
  if (!take('{')) {
    body.value = expression(0);
    return body;
  }
  enter_block();
  size_t capacity = 0;
  while (starts_statement()) APPEND(body.statements, body.count, capacity, statement());
  if (current.kind != '}') body.value = expression(0);
  body.close = current.span;
  expect('}');
  block_depth--;
  return body;
}

// Recovery blocks hold declarations and output before a value or an exit.
static Body recovery_body(void) {
  Body body = { .start = current.span };
  expect('{');
  size_t capacity = 0;
  while (word("let") || output_target()) APPEND(body.statements, body.count, capacity, statement());
  if (word("return") || word("fail")) APPEND(body.statements, body.count, capacity, statement());
  else body.value = expression(0);
  body.close = current.span;
  expect('}');
  return body;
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
    if (current.kind != '.') {
      if (current.kind != IDENTIFIER) fail_at(current.span, "C246", "Expected a variant");
      arm.pattern.qualifier = take_name();
    }
    expect('.');
    arm.pattern.variant = identifier();
    optional_binding(&arm.pattern);
    if (!take(FAT_ARROW)) fail_at(current.span, "C110", "Expected '=>'");
    arm.body = arm_body();
    APPEND(result->arms, result->arm_count, capacity, arm);
    if (!take(',')) break;
  }
  result->close = current.span;
  expect('}');
  block_depth--;
  return result;
}

static Expr *primary(void) {
  if (take('(')) {
    Expr *inner = expression(0);
    expect(')');
    inner->after = current.span;
    return inner;
  }
  Expr *result;
  if (current.kind == STRING_LITERAL) {
    result = node(EXPR_TEXT, NULL);
    // Checked by the lexer, so the copy has no embedded terminator.
    result->text = copy_text();
    advance();
  } else if (current.kind == INTEGER_LITERAL) {
    result = node(EXPR_INTEGER, NULL);
    result->number = current.number;
    advance();
  } else if (current.kind != IDENTIFIER) {
    fail_at(current.span, "C104", "Expected an expression");
  } else if (word("match")) {
    result = match();
  } else if (word("struct") && peek_kind() == '{') {
    result = node(EXPR_STRUCT, NULL);
    advance();
    struct_fields(result, 1);
  } else if (struct_name() && peek_kind() == '{') {
    result = node(EXPR_STRUCT, NULL);
    result->name = take_name();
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
    result->name = take_name();
  }
  result->after = current.span;
  return result;
}

static unsigned rank(int kind) {
  switch (kind) {
    case '*': return 3;
    case '+': case '-': return 2;
    case EQUAL: case DIFFERENT: case LESS_EQUAL: case GREATER_EQUAL: case '<': case '>': return 1;
    default: return 0;
  }
}

static Expr *expression(unsigned precedence) {
  if (nesting++ > 128) fail_at(current.span, "C105", "Expression nesting limit exceeded");
  Expr *left = primary();
  for (;;) {
    Expr *next;
    if (current.kind == '.') {
      next = node(EXPR_MEMBER, left);
      advance();
      if (word("await")) {
        next->kind = EXPR_AWAIT;
        advance();
      } else {
        next->name = identifier();
      }
    } else if (current.kind == '(') {
      next = node(EXPR_CALL, left);
      advance();
      size_t capacity = 0;
      if (current.kind != ')') {
        do APPEND(next->arguments, next->argument_count, capacity, expression(0));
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
        next->body = recovery_body();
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
  optional_binding(pattern);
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

static void repetition(Statement *result) {
  if (current.kind == LABEL) {
    result->name = take_name();
    expect(':');
    if (!word("loop") && !word("for")) fail_at(current.span, "C109", "Expected 'for' or 'loop' after label");
  }
  result->kind = word("loop") ? STATEMENT_LOOP : STATEMENT_WHILE;
  advance();
  if (result->kind == STATEMENT_WHILE) {
    if (current.kind == IDENTIFIER && peek_kind() == IDENTIFIER && token_is(&lookahead, "in")) {
      result->kind = STATEMENT_RANGE;
      result->index = take_name();
      advance();
      result->value = expression(0);
      result->inclusive = take(RANGE_INCLUSIVE);
      if (!result->inclusive && !take(RANGE)) fail_at(current.span, "C108", "Expected '..' or '..='");
      result->end = expression(0);
    } else {
      result->value = expression(0);
    }
  }
  result->body = block();
}

static Statement *simple_statement(void) {
  Statement *result = allocate(sizeof *result);
  result->start = current.span;
  if (current.kind == LABEL || word("for") || word("loop")) {
    repetition(result);
    return result;
  }
  if (current.kind != IDENTIFIER) fail_at(current.span, "C101", "Expected an identifier");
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
    transfer(result);
  } else if (word("let")) {
    advance();
    result->kind = STATEMENT_LET;
    result->name = identifier();
    if (take(':')) result->type = annotation();
    expect('=');
    transfer(result);
  } else {
    if (peek_kind() != '.') {
      const char *name = copy_text();
      fail_at(current.span, "C207", "Unknown output target '%s'", name);
    }
    result->name = take_name();
    size_t capacity = 0;
    while (take('.')) APPEND(result->path, result->path_count, capacity, identifier());
    if (result->path_count == 1 && take('(')) {
      result->kind = STATEMENT_OUTPUT;
      result->value = expression(0);
      expect(')');
      expect('!');
    } else {
      result->kind = STATEMENT_ASSIGN;
      expect('=');
      result->value = expression(0);
    }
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

typedef enum { DEFAULT_ACCESS, PUBLIC_ACCESS, PRIVATE_ACCESS } Access;

static Access access_modifier(void) {
  if ((!word("private") && !word("public")) || peek_kind() == ':') return DEFAULT_ACCESS;
  Access access = word("private") ? PRIVATE_ACCESS : PUBLIC_ACCESS;
  advance();
  return access;
}

static void type_definition(Item *item) {
  item->kind = ITEM_TYPE;
  item->record = word("struct");
  advance();
  item->name = identifier();
  expect('{');
  size_t capacity = 0;
  do {
    Member member = {0};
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
      member.type = annotation();
      expect(')');
    }
    APPEND(item->members, item->member_count, capacity, member);
  } while (take(',') && current.kind != '}');
  expect('}');
  if (item->record) APPEND(structs, struct_count, struct_capacity, item->name.text);
}

static FunctionNode *function(Name owner, int is_static, int is_private) {
  FunctionNode *result = allocate(sizeof *result);
  *result = (FunctionNode){ .owner = owner, .is_static = is_static, .is_private = is_private };
  result->name = identifier();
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
      }
      APPEND(result->parameters, result->parameter_count, capacity, parameter);
    } while (take(','));
    expect(')');
  }
  if (!take(ARROW)) fail_at(current.span, "C107", "Expected '->'");
  result->result = annotation();
  if (take('!')) result->error = annotation();
  result->body = block();
  result->after = current.span;
  return result;
}

static void import_names(Item *item) {
  item->kind = ITEM_IMPORT;
  advance();
  if (current.kind != STRING_LITERAL || current.length >= 32)
    fail_at(current.span, "C103", "Invalid module path");
  item->name = take_name();
  keyword("import");
  expect('{');
  size_t capacity = 0;
  do APPEND(item->names, item->name_count, capacity, identifier());
  while (take(','));
  expect('}');
  expect(';');
}

Script *parse(const char *source, size_t length) {
  Script *script = allocate(sizeof *script);
  size_t capacity = 0;
  pending = 0;
  nesting = block_depth = shape_depth = annotation_depth = 0;
  structs = NULL;
  struct_count = struct_capacity = 0;
  start_lexer(&lexer, source, length);
  advance();
  while (current.kind != EOF) {
    Item item = { .start = current.span };
    if (word("from")) {
      import_names(&item);
    } else if (word("enum") || word("struct")) {
      type_definition(&item);
    } else if (word("fn")) {
      advance();
      item.kind = ITEM_FUNCTION;
      item.function = function((Name){0}, 0, 0);
    } else if (word("impl")) {
      advance();
      item.kind = ITEM_IMPL;
      if (current.kind != IDENTIFIER) fail_at(current.span, "C258", "Expected a named struct after 'impl'");
      item.name = take_name();
      APPEND(script->items, script->count, capacity, item);
      expect('{');
      while (!take('}')) {
        Item method = { .kind = ITEM_FUNCTION, .start = current.span };
        Access access = access_modifier();
        int is_static = word("static");
        if (is_static) advance();
        keyword("fn");
        method.function = function(item.name, is_static, access == PRIVATE_ACCESS);
        APPEND(script->items, script->count, capacity, method);
      }
      continue;
    } else {
      item.kind = ITEM_STATEMENT;
      item.statement = statement();
    }
    APPEND(script->items, script->count, capacity, item);
  }
  return script;
}
