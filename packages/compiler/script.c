#include "internal.h"
#include "lexer.h"
#include <string.h>

typedef struct {
  char name[128];
  Type result;
  Type parameters[SLOTS];
  size_t count;
} Function;

typedef struct {
  char name[128];
  Type payload;
} Variant;

typedef struct {
  char name[128];
  unsigned first;
  unsigned count;
} Enum;

static Enum enums[SLOTS];
static Variant variants[LIMIT / 2];
static unsigned enum_count, variant_count;

static Function functions[SLOTS];
static size_t function_count;
static Function *active;
static unsigned block_depth, loop_depth;
static struct {
  char name[128];
  int has_break;
} loops[MAX_BLOCKS];

typedef struct {
  char name[128];
  Type type;
} Local;

static Local locals[SLOTS];
static size_t local_count;
static Lexer lexer;
static Token current, lookahead;
static int pending;

static int peek_kind(void) {
  if (!pending) {
    next_token(&lexer, &lookahead);
    pending = 1;
  }
  return lookahead.kind;
}
static int input_enabled, output_enabled, error_enabled, console_enabled;

static void advance(void) {
  if (pending) {
    current = lookahead;
    pending = 0;
  } else {
    next_token(&lexer, &current);
  }
  locate(current.span);
  if (current.error_code) fail(current.error_code, "%s", current.message);
}

static int take(int kind) {
  if (current.kind != kind) return 0;
  advance();
  return 1;
}

static void expect(int kind) {
  if (!take(kind)) fail("C100", "Expected '%c'", kind);
}

static void identifier(char name[128]) {
  if (current.kind != IDENTIFIER) fail("C101", "Expected an identifier");
  strcpy(name, current.text);
  advance();
}

static int word(const char *name) {
  return current.kind == IDENTIFIER && !strcmp(current.text, name);
}

static void keyword(const char *expected) {
  if (current.kind != IDENTIFIER || strcmp(current.text, expected))
    fail("C102", "Expected '%s'", expected);
  advance();
}

static void imports(void) {
  if (current.kind != STRING_LITERAL || strlen(current.text) >= 32)
    fail("C103", "Invalid module path");
  char module[32];
  strcpy(module, current.text);
  advance();
  keyword("import");
  expect('{');
  do {
    if (current.kind != IDENTIFIER) fail("C101", "Expected an identifier");
    const char *name = current.text;
    int *enabled = NULL;
    if (!strcmp(name, "stdin")) enabled = &input_enabled;
    if (!strcmp(name, "stdout")) enabled = &output_enabled;
    if (!strcmp(name, "stderr")) enabled = &error_enabled;
    if (!strcmp(name, "console")) enabled = &console_enabled;
    if (!enabled) fail("C201", "Unknown import '%s'", name);
    if (*enabled) fail("C202", "Duplicate import '%s'", name);
    const char *path = enabled == &console_enabled ? "std/console" : "std/io";
    if (strcmp(module, path)) fail("C203", "'%s' belongs to '%s'", name, path);
    *enabled = 1;
    advance();
  } while (take(','));
  expect('}');
  expect(';');
}

static Type expression(unsigned precedence, unsigned nesting);

static Type annotation(void);

static Type enum_type(void) {
  for (unsigned i = 0; i < enum_count; i++)
    if (word(enums[i].name)) return FIRST_ENUM + i;
  return EMPTY;
}

static void enum_definition(void) {
  if (enum_count == SLOTS - FIRST_ENUM) fail("C228", "Too many enums");
  if (enum_type() || word("int") || word("bool") || word("string") || word("Option"))
    fail("C229", "Duplicate type '%s'", current.text);
  Enum *type = &enums[enum_count];
  identifier(type->name);
  type->first = variant_count;
  type->count = 0;
  expect('{');
  do {
    if (type->count == 255 || variant_count == LIMIT / 2)
      fail("C230", "Too many variants");
    for (unsigned i = type->first; i < variant_count; i++)
      if (word(variants[i].name)) fail("C231", "Duplicate variant '%s'", current.text);
    Variant *variant = &variants[variant_count++];
    identifier(variant->name);
    variant->payload = EMPTY;
    if (take('(')) {
      variant->payload = annotation();
      if (variant->payload > BOOLEAN) fail("C232", "Expected int, string or bool");
      expect(')');
    }
    type->count++;
  } while (take(',') && current.kind != '}');
  expect('}');
  emit('Q');
  emit(FIRST_ENUM + enum_count++);
  emit(type->count);
  for (unsigned i = type->first; i < variant_count; i++) emit(variants[i].payload);
}

static unsigned variant_index(Type type) {
  Enum *definition = &enums[type - FIRST_ENUM];
  advance();
  expect('.');
  for (unsigned i = 0; i < definition->count; i++) {
    if (word(variants[definition->first + i].name)) {
      advance();
      return i;
    }
  }
  fail("C233", "Unknown variant of '%s'", definition->name);
}

static Type payload_type(Type type, unsigned index) {
  return variants[enums[type - FIRST_ENUM].first + index].payload;
}

static Type constructor(Type type, unsigned nesting) {
  unsigned index = variant_index(type);
  Type payload = payload_type(type, index);
  if (payload) {
    expect('(');
    if (expression(0, nesting + 1) != payload) fail("C234", "Wrong variant payload type");
    expect(')');
  } else if (current.kind == '(') {
    fail("C235", "This variant takes no value");
  }
  emit('Z');
  emit(type);
  emit(index);
  return type;
}

static Type primary(unsigned nesting) {
  if (take('(')) {
    Type type = expression(0, nesting + 1);
    expect(')');
    return type;
  }
  if (current.kind == STRING_LITERAL) {
    emit('S');
    for (size_t i = 0; current.text[i]; i++) emit(current.text[i]);
    emit(0);
    advance();
    return TEXT;
  }
  if (current.kind == INTEGER_LITERAL) {
    emit('N');
    for (int shift = 0; shift < 32; shift += 8) emit(current.number >> shift);
    advance();
    return INTEGER;
  }
  if (current.kind != IDENTIFIER) fail("C104", "Expected an expression");
  if (input_enabled && !strcmp(current.text, "stdin")) {
    advance();
    expect('.');
    keyword("read_line");
    expect('(');
    expect(')');
    expect('.');
    keyword("await");
    expect('!');
    if (take('!')) {
      emit('R');
    } else if (take('.')) {
      keyword("or_else");
      expect('(');
      if (expression(0, nesting + 1) != TEXT)
        fail("C209", "or_else expects a string");
      expect(')');
      emit('F');
    } else {
      emit('O');
      return OPTIONAL_TEXT;
    }
    return TEXT;
  }
  if (word("true") || word("false")) {
    emit(word("true") ? 'T' : 'B');
    advance();
    return BOOLEAN;
  }
  Type named = enum_type();
  if (named && peek_kind() == '.') return constructor(named, nesting);
  for (size_t i = 0; i < function_count; i++) {
    Function *fn = &functions[i];
    if (!word(fn->name)) continue;
    advance();
    expect('(');
    for (size_t j = 0; j < fn->count; j++) {
      if (j) expect(',');
      if (expression(0, nesting + 1) != fn->parameters[j])
        fail("C210", "Wrong type for argument %zu of '%s'", j + 1, fn->name);
    }
    expect(')');
    emit('C');
    emit(i);
    return fn->result;
  }
  for (size_t i = 0; i < local_count; i++) {
    if (!strcmp(current.text, locals[i].name)) {
      emit('L');
      emit(i);
      advance();
      return locals[i].type;
    }
  }
  fail("C001", "Unknown variable '%s'", current.text);
}

static Type expression(unsigned precedence, unsigned nesting) {
  if (nesting > 128) fail("C105", "Expression nesting limit exceeded");
  Type type = primary(nesting);
  for (;;) {
    int op = current.kind;
    int comparison = 0;
    switch (op) {
      case EQUAL: comparison = '='; break;
      case DIFFERENT: comparison = '~'; break;
      case LESS_EQUAL: comparison = '['; break;
      case GREATER_EQUAL: comparison = ']'; break;
      case '<': case '>': comparison = op; break;
    }
    unsigned rank = op == '*' ? 3 : (op == '+' || op == '-') ? 2 : comparison ? 1 : 0;
    if (rank <= precedence) return type;
    Span operator_span = current.span;
    advance();
    Type rhs = expression(rank, nesting + 1);
    if (comparison) {
      if (type != rhs || type >= OPTIONAL_TEXT ||
          (type != INTEGER && comparison != '=' && comparison != '~')) {
        locate(operator_span);
        fail("C211", "Incompatible comparison operands");
      }
      emit(comparison);
      type = BOOLEAN;
      continue;
    }
    if (type != INTEGER || rhs != INTEGER) {
      locate(operator_span);
      fail("C204", "Operator '%c' expects integer operands", op);
    }
    emit(op);
  }
}

static Local *binding(void) {
  if (local_count == SLOTS) fail("C205", "Too many variables");
  Local *local = &locals[local_count];
  Span name = current.span;
  identifier(local->name);
  for (size_t i = 0; i < local_count; i++) {
    if (!strcmp(local->name, locals[i].name)) {
      locate(name);
      fail("C206", "Duplicate variable '%s'", local->name);
    }
  }
  return local;
}

static void declaration(void) {
  Local *local = binding();
  expect('=');
  local->type = expression(0, 0);
  emit('V');
  emit(local_count++);
}

static void output(void) {
  const char *name = current.text;
  int log = console_enabled && !strcmp(name, "console");
  int err = error_enabled && !strcmp(name, "stderr");
  if (!log && !err && !(output_enabled && !strcmp(name, "stdout")))
    fail("C207", "Unknown output target '%s'", name);
  advance();
  expect('.');
  keyword(log ? "log" : "write_line");
  expect('(');
  Span argument = current.span;
  Type type = expression(0, 0);
  if (type >= FIRST_ENUM) fail("C236", "Use if let to inspect an enum");
  if (type == OPTIONAL_TEXT) fail("C212", "Extract the optional string first");
  if (!log && type != TEXT) {
    locate(argument);
    fail("C208", "write_line expects a string");
  }
  expect(')');
  expect('!');
  emit(err ? 'E' : 'W');
}

static Type annotation(void) {
  Type type;
  if (word("int")) type = INTEGER;
  else if (word("string")) type = TEXT;
  else if (word("bool")) type = BOOLEAN;
  else if (word("Option")) {
    advance();
    expect('<');
    keyword("string");
    expect('>');
    return OPTIONAL_TEXT;
  } else {
    type = enum_type();
    if (!type) fail("C213", "Expected a type");
  }
  advance();
  return type;
}

static size_t reserve_length(void) {
  size_t field = position();
  emit(0);
  emit(0);
  return field;
}

static int statement(void);

static int block(void) {
  expect('{');
  if (++block_depth > MAX_BLOCKS) fail("C106", "Block nesting limit exceeded");
  size_t saved = local_count;
  int exits = FALLTHROUGH;
  while (!take('}')) {
    if (current.kind == EOF) fail("C100", "Expected '}'");
    if (!(exits & FALLTHROUGH)) fail("C214", "Unreachable statement");
    exits = (exits & ~FALLTHROUGH) | statement();
  }
  local_count = saved;
  block_depth--;
  return exits;
}

static void pattern(void) {
  Type type = enum_type();
  unsigned index = 0;
  Type payload = TEXT;
  if (type && peek_kind() == '.') {
    index = variant_index(type);
    payload = payload_type(type, index);
  } else {
    keyword("Some");
    type = OPTIONAL_TEXT;
  }
  if (payload) {
    expect('(');
    Local *value = binding();
    value->type = payload;
    expect(')');
  } else if (current.kind == '(') {
    fail("C235", "This variant takes no value");
  }
  expect('=');
  if (expression(0, 0) != type) {
    if (type == OPTIONAL_TEXT) fail("C215", "Some expects Option<string>");
    fail("C237", "Pattern expects '%s'", enums[type - FIRST_ENUM].name);
  }
  if (type == OPTIONAL_TEXT) {
    emit('M');
  } else {
    emit('m');
    emit(index);
    emit(payload);
  }
  if (payload) emit(local_count++);
}

static int conditional(void) {
  size_t saved = local_count;
  if (word("let")) {
    advance();
    pattern();
  } else {
    if (expression(0, 0) != BOOLEAN) fail("C216", "Expected a bool condition");
    emit('I');
  }
  size_t yes = reserve_length();
  size_t no = reserve_length();
  int left = block();
  local_count = saved;
  // Both lengths are relative to the start of the branch bodies.
  patch_length(yes, no + 2);
  int right = FALLTHROUGH;
  if (word("else")) {
    advance();
    if (word("if")) {
      if (++block_depth > MAX_BLOCKS) fail("C106", "Block nesting limit exceeded");
      advance();
      right = conditional();
      block_depth--;
    } else {
      right = block();
    }
  }
  patch_length(no, no + 2);
  return left | right;
}

static unsigned label_distance(void) {
  for (unsigned distance = 0; distance < loop_depth; distance++) {
    if (!strcmp(loops[loop_depth - distance - 1].name, current.text)) return distance;
  }
  return loop_depth;
}

static int repetition(void) {
  if (loop_depth == MAX_BLOCKS) fail("C106", "Block nesting limit exceeded");
  loops[loop_depth].name[0] = 0;
  loops[loop_depth].has_break = 0;
  if (current.kind == LABEL) {
    if (label_distance() != loop_depth) fail("C226", "Duplicate loop label '%s'", current.text);
    strcpy(loops[loop_depth].name, current.text);
    advance();
    expect(':');
    if (!word("loop") && !word("for")) fail("C109", "Expected 'for' or 'loop' after label");
  }
  int indefinite = word("loop");
  advance();
  size_t saved = local_count;
  // A range evaluates both endpoints once. Its slot belongs to the body.
  int range = !indefinite && current.kind == IDENTIFIER &&
              peek_kind() == IDENTIFIER && !strcmp(lookahead.text, "in");
  if (range) {
    Local *index = binding();
    keyword("in");
    if (expression(0, 0) != INTEGER) fail("C223", "Expected an integer range start");
    int inclusive = take(RANGE_INCLUSIVE);
    if (!inclusive && !take(RANGE)) fail("C108", "Expected '..' or '..='");
    if (expression(0, 0) != INTEGER) fail("C224", "Expected an integer range end");
    index->type = INTEGER;
    emit(inclusive ? 'H' : 'G');
    emit(local_count++);
  }
  if (!range) emit('P');
  size_t body = reserve_length();
  if (!range && !indefinite) {
    if (expression(0, 0) != BOOLEAN) fail("C216", "Expected a bool condition");
    emit('J');
  }
  loop_depth++;
  int exits = block();
  loop_depth--;
  local_count = saved;
  patch_length(body, body + 2);
  int result = exits & RETURNED;
  if (!indefinite || loops[loop_depth].has_break) result |= FALLTHROUGH;
  return result;
}

static int statement(void) {
  if (current.kind == LABEL) return repetition();
  if (current.kind != IDENTIFIER) fail("C101", "Expected an identifier");
  if (word("if")) {
    advance();
    return conditional();
  }
  if (word("for") || word("loop")) return repetition();
  if (word("break") || word("continue")) {
    if (!loop_depth) fail("C225", "'%s' outside a loop", current.text);
    int stop = word("break");
    advance();
    unsigned distance = 0;
    if (current.kind == LABEL) {
      distance = label_distance();
      if (distance == loop_depth) fail("C227", "Unknown loop label '%s'", current.text);
      advance();
    }
    expect(';');
    if (stop) loops[loop_depth - distance - 1].has_break = 1;
    if (distance) {
      emit(stop ? 'X' : 'Y');
      emit(distance);
    } else {
      emit(stop ? 'K' : 'A');
    }
    return stop ? BROKEN : CONTINUED;
  }
  int exits = FALLTHROUGH;
  if (word("return")) {
    exits = RETURNED;
    if (!active) fail("C217", "Return outside a function");
    advance();
    if (expression(0, 0) != active->result) fail("C218", "Wrong return type");
    emit('U');
  } else if (word("let")) {
    advance();
    declaration();
  } else {
    output();
  }
  expect(';');
  return exits;
}

static void function_definition(void) {
  if (function_count == SLOTS) fail("C219", "Too many functions");
  for (size_t i = 0; i < function_count; i++)
    if (word(functions[i].name)) fail("C220", "Duplicate function '%s'", current.text);
  active = &functions[function_count];
  identifier(active->name);
  size_t saved = local_count;
  Local outer[SLOTS];
  memcpy(outer, locals, saved * sizeof(Local));
  local_count = 0;
  expect('(');
  if (!take(')')) {
    do {
      if (local_count == 255) fail("C221", "Too many parameters");
      Local *parameter = binding();
      expect(':');
      parameter->type = annotation();
      active->parameters[local_count++] = parameter->type;
    } while (take(','));
    expect(')');
  }
  active->count = local_count;
  if (!take(ARROW)) fail("C107", "Expected '->'");
  active->result = annotation();
  emit('D');
  emit(function_count++);
  emit(local_count);
  for (size_t i = 0; i < local_count; i++) emit(locals[i].type);
  emit(active->result);
  size_t body = reserve_length();
  if (block() & FALLTHROUGH) fail("C222", "Missing return in '%s'", active->name);
  patch_length(body, body + 2);
  active = NULL;
  local_count = saved;
  memcpy(locals, outer, saved * sizeof(Local));
}

void compile_script(FILE *source) {
  local_count = function_count = block_depth = loop_depth = 0;
  enum_count = variant_count = 0;
  active = NULL;
  input_enabled = output_enabled = error_enabled = console_enabled = 0;
  pending = 0;
  start_lexer(&lexer, source);
  advance();
  int reachable = 1;
  while (current.kind != EOF) {
    if (!reachable) fail("C214", "Unreachable statement");
    if (word("from")) {
      advance();
      imports();
    } else if (word("enum")) {
      advance();
      enum_definition();
    } else if (word("function")) {
      advance();
      function_definition();
    } else {
      reachable = statement() & FALLTHROUGH;
    }
  }
}
