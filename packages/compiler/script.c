#include "internal.h"
#include "lexer.h"
#include <string.h>

typedef struct {
  char name[128];
  Type result;
  Type owner;
  Type references[2];
  unsigned char writes[SLOTS];
  unsigned char recursive_limits[SLOTS];
  int fresh_result;
  int receiver;
  int restricted;
  int fallible;
  Type parameters[SLOTS];
  size_t count;
} Function;

typedef struct {
  char name[128];
  Type payload;
  int restricted;
  int readonly;
} Variant;

typedef struct {
  char name[128];
  int record;
  Type base;
  int tracking_receiver;
  unsigned char frozen[SLOTS];
  Function *method;
  int bound;
  uint32_t shape_hash;
  unsigned first;
  unsigned depth;
  unsigned count;
} Enum;

enum { STANDARD_TYPES = LINE_RESULT - FIRST_ENUM + 1 };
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
  unsigned group;
  unsigned char invalid;
} Local;

static Local locals[SLOTS];
static size_t local_count;
// A group tracks the identity of a fresh local record across inferred
// aliases and bound methods. Zero means its provenance is unknown.
enum { NEW_RECORD = LIMIT + 1, MOVED = 1, LIVE_ALIAS = 2 };
typedef struct {
  unsigned loop;
  int escaped;
} Ownership;

static Ownership groups[LIMIT + 1];
static unsigned group_count, origin;
static size_t move_floor;

static void require_live(const Local *local) {
  if (local->invalid == MOVED) fail("C275", "Use of moved variable '%s'", local->name);
  if (local->invalid == LIVE_ALIAS) fail("C276", "Alias '%s' is still used after move", local->name);
}

static void escape(unsigned group) {
  if (group && group != NEW_RECORD) groups[group].escaped = 1;
}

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
static size_t reserve_length(void);
static Type expected_expression(Type expected, unsigned nesting);
static Type expression_value(Type expected, unsigned nesting, unsigned *capture);
static Local *binding(void);
static void declaration(void);
static void output(void);
static int statement(void);
static Type match_expression(unsigned nesting);
static Type expected_type;
static int uses_enums;
static unsigned annotation_depth, shape_depth;

static int generic_name(void) {
  return word("Option") || word("Result");
}

static int family(Type type, const char *name) {
  return type >= FIRST_ENUM && !strcmp(enums[type - FIRST_ENUM].name, name);
}

static Type standard_enum(const char *name, Type success, Type failure) {
  int option = !strcmp(name, "Option");
  const char *first = option ? "Some" : "Ok";
  const char *second = option ? "None" : "Err";
  for (unsigned i = 0; i < enum_count; i++) {
    Enum *e = &enums[i];
    if (!strcmp(e->name, name) && variants[e->first].payload == success &&
        variants[e->first + 1].payload == failure) return FIRST_ENUM + i;
  }
  if (enum_count == SLOTS - FIRST_ENUM || variant_count + 2 > LIMIT / 2)
    fail("C228", "Too many enums");
  unsigned depth = 1;
  if (success >= FIRST_ENUM) depth += enums[success - FIRST_ENUM].depth;
  if (failure >= FIRST_ENUM && depth <= enums[failure - FIRST_ENUM].depth)
    depth = enums[failure - FIRST_ENUM].depth + 1;
  if (depth > MAX_TAGS) fail("C238", "Enum nesting limit exceeded");
  Enum *e = &enums[enum_count++];
  *e = (Enum){ .first = variant_count };
  strcpy(e->name, name);
  e->depth = depth;
  e->count = 2;
  strcpy(variants[variant_count].name, first);
  variants[variant_count++].payload = success;
  strcpy(variants[variant_count].name, second);
  variants[variant_count++].payload = failure;
  return FIRST_ENUM + enum_count - 1;
}

static void standard_types(void) {
  standard_enum("Option", TEXT, EMPTY);
  Enum *io = &enums[enum_count++];
  strcpy(io->name, "IoError");
  io->first = variant_count;
  io->depth = io->count = 1;
  strcpy(variants[variant_count].name, "Read");
  variants[variant_count++].payload = TEXT;
  standard_enum("Result", LINE_OPTION, IO_ERROR);
}

// A view changes the permissions checked at compile time. The VM always
// uses the original record layout and shares its storage.
static Type layout(Type type) {
  if (type >= FIRST_ENUM && enums[type - FIRST_ENUM].base)
    return enums[type - FIRST_ENUM].base;
  return type;
}

static void emit_types(void) {
  // Specializations may first appear inside a function. Register all tables
  // before any executable code, preserving relative branch lengths.
  unsigned char header[LIMIT];
  size_t size = 0;
  for (unsigned i = 0; i < enum_count; i++) {
    Enum *e = &enums[i];
    if (e->method || e->base) continue;
    if (size + e->count + 3 > LIMIT) fail("C901", "Program too large");
    header[size++] = e->record ? 'R' : !strcmp(e->name, "Option") ? 'q' : !strcmp(e->name, "Result") ? 'd' : 'Q';
    header[size++] = FIRST_ENUM + i;
    header[size++] = e->count;
    for (unsigned j = 0; j < e->count; j++) header[size++] = layout(variants[e->first + j].payload);
  }
  prepend(header, size);
}

static Type enum_type(void) {
  if (word("Self")) {
    if (!active || !active->owner) fail("C266", "'Self' requires an enclosing impl");
    return active->owner;
  }
  for (unsigned i = STANDARD_TYPES; i < enum_count; i++)
    if (word(enums[i].name)) return FIRST_ENUM + i;
  return EMPTY;
}

static Type register_type(Enum definition, const Variant *members) {
  if (enum_count == SLOTS - FIRST_ENUM || variant_count + definition.count > LIMIT / 2)
    fail("C230", "Too many type definitions or members");
  definition.first = variant_count;
  if (definition.count) memcpy(variants + variant_count, members, definition.count * sizeof(Variant));
  variant_count += definition.count;
  enums[enum_count] = definition;
  return FIRST_ENUM + enum_count++;
}

typedef enum { DEFAULT_ACCESS, PUBLIC_ACCESS, PRIVATE_ACCESS } Access;

static Access access_modifier(void) {
  if ((!word("private") && !word("public")) || peek_kind() == ':') return DEFAULT_ACCESS;
  Access access = word("private") ? PRIVATE_ACCESS : PUBLIC_ACCESS;
  advance();
  return access;
}

static int inside_impl(Type owner) {
  return active && active->owner == layout(owner);
}

static void type_definition(int record) {
  if (enum_count == SLOTS - FIRST_ENUM) fail("C228", "Too many enums");
  if (enum_type() || word("int") || word("bool") || word("string") || generic_name() || word("IoError"))
    fail("C229", "Duplicate type '%s'", current.text);
  Enum definition = { .record = record };
  Enum *type = &definition;
  identifier(type->name);
  type->depth = !record;
  Variant members[SLOTS];
  // Generic annotations can register types before these members are published.
  expect('{');
  do {
    if (type->count == 255 || variant_count == LIMIT / 2)
      fail("C230", "Too many variants");
    Access access = record ? access_modifier() : DEFAULT_ACCESS;
    int readonly = record && word("readonly") && peek_kind() != ':';
    if (readonly) {
      advance();
      if (access == DEFAULT_ACCESS) access = access_modifier();
    }
    for (unsigned i = 0; i < type->count; i++)
      if (word(members[i].name)) {
        if (record) fail("C252", "Duplicate field '%s'", current.text);
        fail("C231", "Duplicate variant '%s'", current.text);
      }
    Variant *variant = &members[type->count];
    variant->restricted = access == PRIVATE_ACCESS;
    variant->readonly = readonly;
    identifier(variant->name);
    variant->payload = EMPTY;
    if (record || take('(')) {
      if (record) expect(':');
      variant->payload = annotation();
      if (!record) expect(')');
      if (!record && variant->payload >= FIRST_ENUM) {
        unsigned depth = enums[variant->payload - FIRST_ENUM].depth + 1;
        if (depth > MAX_TAGS) fail("C238", "Enum nesting limit exceeded");
        if (depth > type->depth) type->depth = depth;
      }
    }
    type->count++;
  } while (take(',') && current.kind != '}');
  expect('}');
  register_type(definition, members);
}

static int is_struct(Type type) {
  return type >= FIRST_ENUM && enums[type - FIRST_ENUM].record;
}

static int find_member(Type type) {
  Enum *definition = &enums[type - FIRST_ENUM];
  for (unsigned i = 0; i < definition->count; i++) {
    if (word(variants[definition->first + i].name)) return i;
  }
  return -1;
}

static Type intern_view(Type owner, const unsigned char *frozen, int tracking) {
  Enum *base = &enums[owner - FIRST_ENUM];
  for (unsigned i = STANDARD_TYPES; i < enum_count; i++) {
    Enum *view = &enums[i];
    if (view->base == owner && view->tracking_receiver == tracking &&
        !memcmp(view->frozen, frozen, base->count)) return FIRST_ENUM + i;
  }
  if (enum_count == SLOTS - FIRST_ENUM) fail("C230", "Too many type definitions or members");
  Enum *view = &enums[enum_count];
  *view = *base;
  view->base = owner;
  view->tracking_receiver = tracking;
  memcpy(view->frozen, frozen, base->count);
  return FIRST_ENUM + enum_count++;
}

static unsigned member_index(Type type) {
  int index = find_member(type);
  if (index >= 0) {
    if (variants[enums[type - FIRST_ENUM].first + index].restricted && !inside_impl(type))
      fail("C267", "Field '%s' is private to '%s'", current.text, enums[type - FIRST_ENUM].name);
    advance();
    return index;
  }
  Enum *definition = &enums[type - FIRST_ENUM];
  if (definition->record && !definition->name[0])
    fail("C251", "Unknown field '%s' of anonymous struct", current.text);
  if (definition->record) fail("C251", "Unknown field '%s' of '%s'", current.text, definition->name);
  fail("C233", "Unknown variant of '%s'", definition->name);
}

static unsigned variant_index(Type type) {
  if (is_struct(type)) fail("C245", "Expected an enum");
  if (current.kind != '.') advance();
  expect('.');
  return member_index(type);
}

static Type payload_type(Type type, unsigned index) {
  return variants[enums[type - FIRST_ENUM].first + index].payload;
}

static Type constructor(Type type, unsigned nesting) {
  unsigned index = variant_index(type);
  Type payload = payload_type(type, index);
  if (payload) {
    expect('(');
    if (expected_expression(payload, nesting + 1) != payload) fail("C234", "Wrong variant payload type");
    expect(')');
  } else if (current.kind == '(') {
    fail("C235", "This variant takes no value");
  }
  emit('Z');
  emit(type);
  emit(index);
  return type;
}

static Type struct_literal(Type type, unsigned nesting) {
  Enum *definition = &enums[type - FIRST_ENUM];
  unsigned char order[SLOTS], seen[SLOTS] = {0};
  unsigned count = 0;
  if (!inside_impl(type)) {
    for (unsigned i = 0; i < definition->count; i++)
      if (variants[definition->first + i].restricted)
        fail("C268", "Only impl %s can construct this struct", definition->name);
  }
  advance();
  expect('{');
  while (current.kind != '}') {
    unsigned index = member_index(type);
    Variant *field = &variants[definition->first + index];
    if (seen[index]) fail("C252", "Duplicate field '%s'", field->name);
    seen[index] = 1;
    order[count++] = index;
    expect(':');
    if (expected_expression(field->payload, nesting + 1) != field->payload)
      fail("C253", "Wrong type for field '%s'", field->name);
    if (!take(',')) break;
  }
  for (unsigned i = 0; i < definition->count; i++)
    if (!seen[i]) fail("C254", "Missing field '%s'", variants[definition->first + i].name);
  expect('}');
  emit('F');
  emit(type);
  for (unsigned i = 0; i < count; i++) emit(order[i]);
  return type;
}

// Nested literals reserve separate slices until their field types are known.
static Variant pending_fields[LIMIT / 2];
static unsigned pending_count;

static Type intern_shape(const Variant *fields, unsigned count) {
  // FNV-1a filters candidates. Only exact signatures share a layout.
  uint32_t hash = 2166136261u;
  for (unsigned i = 0; i < count; i++) {
    const unsigned char *name = (const unsigned char *)fields[i].name;
    while (*name) hash = (hash ^ *name++) * 16777619u;
    hash = (hash ^ fields[i].payload) * 16777619u;
  }
  for (unsigned i = STANDARD_TYPES; i < enum_count; i++) {
    Enum *candidate = &enums[i];
    if (candidate->name[0] || candidate->count != count || candidate->shape_hash != hash)
      continue;
    unsigned j = 0;
    for (; j < count; j++) {
      Variant *field = &variants[candidate->first + j];
      if (field->payload != fields[j].payload || strcmp(field->name, fields[j].name)) break;
    }
    if (j == count) return FIRST_ENUM + i;
  }
  Enum shape = { .record = 1, .count = count, .shape_hash = hash };
  return register_type(shape, fields);
}

static Type anonymous_struct(unsigned nesting, int literal) {
  advance();
  expect('{');
  if (current.kind == '}') fail("C255", "Expected at least one field");
  Variant *fields = pending_fields + pending_count;
  unsigned char order[SLOTS];
  unsigned count = 0;
  do {
    if (count == 255 || pending_count == LIMIT / 2) fail("C230", "Too many fields");
    unsigned index = 0;
    while (index < count && strcmp(fields[index].name, current.text) < 0) index++;
    if (index < count && word(fields[index].name))
      fail("C252", "Duplicate field '%s'", current.text);
    // Sort the layout only. Emit expressions in source order.
    memmove(fields + index + 1, fields + index, (count - index) * sizeof(Variant));
    for (unsigned i = 0; i < count; i++)
      if (order[i] >= index) order[i]++;
    order[count++] = index;
    pending_count++;
    identifier(fields[index].name);
    expect(':');
    Type hint = EMPTY;
    if (literal && is_struct(expected_type)) {
      Enum *expected = &enums[expected_type - FIRST_ENUM];
      for (unsigned i = 0; i < expected->count; i++) {
        Variant *field = &variants[expected->first + i];
        if (!strcmp(field->name, fields[index].name)) {
          hint = field->payload;
          break;
        }
      }
    }
    fields[index].payload = literal ? expected_expression(hint, nesting + 1) : annotation();
  } while (take(',') && current.kind != '}');
  expect('}');
  Type type = intern_shape(fields, count);
  pending_count -= count;
  if (!literal) return type;
  emit('F');
  emit(type);
  for (unsigned i = 0; i < count; i++) emit(order[i]);
  return type;
}

static Function *lookup_function(Type owner) {
  for (size_t i = 0; i < function_count; i++)
    if (functions[i].owner == owner && word(functions[i].name)) return &functions[i];
  return NULL;
}

// Writes through this and its aliases are part of the method's contract.
// Check it when capturing the method as well as when calling it directly.
static void check_receiver(Type type, Function *method) {
  Enum *view = &enums[type - FIRST_ENUM];
  for (unsigned i = 0; i < view->count; i++) {
    // Recursive calls can appear before the last assignment in this body.
    if (method == active && view->frozen[i]) method->recursive_limits[i] = 1;
    if (!method->writes[i]) continue;
    if (view->frozen[i])
      fail("C272", "Method '%s' requires write access to '%s'", method->name,
           variants[view->first + i].name);
    if (view->tracking_receiver) active->writes[i] = 1;
  }
}

static Type call(Function *fn, int bound, int indirect, unsigned nesting) {
  unsigned receiver_group = bound ? origin : 0;
  expect('(');
  // A bound call already has its receiver on the operand stack.
  unsigned first = bound ? 1 : 0;
  // With a single reference input, no global variables and a scalar
  // return, the callee has nowhere else to store that object's identity.
  unsigned references = bound;
  for (size_t i = first; i < fn->count; i++) references += fn->parameters[i] >= FIRST_ENUM;
  int borrows = references == 1 && fn->result < FIRST_ENUM;
  if (bound && !borrows) escape(receiver_group);
  for (size_t i = first; i < fn->count; i++) {
    if (i > first) expect(',');
    unsigned group;
    Type expected = fn->parameters[i];
    Type actual = expression_value(!i && fn->receiver ? EMPTY : expected, nesting + 1, &group);
    if (!borrows) escape(group);
    if (!i && fn->receiver) {
      if (layout(actual) == fn->owner) {
        check_receiver(actual, fn);
        continue;
      }
    } else if (actual == expected) {
      continue;
    }
    fail("C210", "Wrong type for argument %zu of '%s'", i + 1 - first, fn->name);
  }
  if (indirect && bound && current.kind != ')' && (first == fn->count || current.kind == ','))
    fail("C263", "Bound method '%s' already has a receiver", fn->name);
  expect(')');
  if (indirect) {
    emit('k');
    emit(fn->count - first);
  } else {
    emit('C');
    emit(fn - functions);
  }
  origin = fn->fresh_result && fn != active ? NEW_RECORD : 0;
  return fn->result;
}

static Type method_call(Type owner, int bound, unsigned nesting) {
  Type receiver = owner;
  owner = layout(owner);
  Function *method = lookup_function(owner);
  if (!method)
    fail("C256", "Unknown method '%s' of '%s'", current.text, enums[owner - FIRST_ENUM].name);
  if (method->restricted && !inside_impl(owner))
    fail("C269", "Method '%s' is private to '%s'", method->name, enums[owner - FIRST_ENUM].name);
  if (bound && !method->receiver)
    fail("C259", "Call '%s.%s' on the type", enums[owner - FIRST_ENUM].name, method->name);
  if (bound) check_receiver(receiver, method);
  advance();
  if (current.kind == '(') return call(method, bound, 0, nesting);

  // Keep bound and unbound references distinct even for the same method.
  Type *reference = &method->references[bound];
  if (!*reference) {
    Enum descriptor = { .method = method, .bound = bound };
    *reference = register_type(descriptor, NULL);
  }
  emit('M');
  emit(*reference);
  emit(method - functions);
  emit(bound);
  return *reference;
}

static Type fresh(Type type) {
  origin = NEW_RECORD;
  return type;
}

static Type primary(unsigned nesting) {
  if (word("struct") && peek_kind() == '{') return fresh(anonymous_struct(nesting, 1));
  if (word("match")) {
    size_t outer = move_floor;
    move_floor = local_count;
    Type result = match_expression(nesting);
    move_floor = outer;
    origin = 0;
    return result;
  }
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
  if (word("IoError") && peek_kind() == '.') {
    uses_enums = 1;
    return constructor(IO_ERROR, nesting);
  }
  if (generic_name() && peek_kind() == '<') return constructor(annotation(), nesting);
  if (word("Some") || word("None") || word("Ok") || word("Err")) {
    uses_enums = 1;
    int option = word("Some") || word("None");
    unsigned tag = word("None") || word("Err");
    Type type = expected_type;
    advance();
    Type payload = EMPTY;
    if (!option || !tag) {
      expect('(');
      Type inner = family(type, option ? "Option" : "Result") ? payload_type(type, tag) : EMPTY;
      payload = expected_expression(inner, nesting + 1);
      expect(')');
    }
    if (option && !tag) type = standard_enum("Option", payload, EMPTY);
    else if (!family(type, option ? "Option" : "Result"))
      fail("C239", "Specify the enum type or use a typed return");
    if (payload_type(type, tag) != payload) fail("C234", "Wrong variant payload type");
    emit('Z');
    emit(type);
    emit(tag);
    return type;
  }
  if (input_enabled && !strcmp(current.text, "stdin")) {
    advance();
    expect('.');
    keyword("read_line");
    expect('(');
    expect(')');
    expect('.');
    keyword("await");
    uses_enums = 1;
    emit('r');
    return LINE_RESULT;
  }
  if (word("true") || word("false")) {
    emit(word("true") ? 'T' : 'B');
    advance();
    return BOOLEAN;
  }
  Type named = enum_type();
  if (is_struct(named) && peek_kind() == '{') return fresh(struct_literal(named, nesting));
  if (named && peek_kind() == '.') {
    if (!is_struct(named)) return constructor(named, nesting);
    advance();
    expect('.');
    return method_call(named, 0, nesting);
  }
  Function *fn = lookup_function(EMPTY);
  if (fn && peek_kind() == '(') {
    advance();
    return call(fn, 0, 0, nesting);
  }
  for (size_t i = 0; i < local_count; i++) {
    if (!strcmp(current.text, locals[i].name)) {
      require_live(&locals[i]);
      origin = locals[i].group;
      emit('L');
      emit(i);
      advance();
      return locals[i].type;
    }
  }
  if (word("this")) fail("C260", "No 'this' receiver in this function");
  fail("C001", "Unknown variable '%s'", current.text);
}

static Type as_expected(Type result, Type expected) {
  if (result != expected && is_struct(result) && layout(result) == layout(expected)) {
    Enum *source = &enums[result - FIRST_ENUM];
    Enum *target = &enums[expected - FIRST_ENUM];
    for (unsigned i = 0; i < source->count; i++) {
      if (target->frozen[i]) continue;
      Variant *field = &variants[source->first + i];
      if (source->frozen[i])
        fail("C273", "Cannot restore write access to field '%s'", field->name);
      // Returning or passing an alias grants the callee the target permissions.
      if (source->tracking_receiver && !field->readonly) active->writes[i] = 1;
    }
    return expected;
  }
  return result;
}

static Type expression_value(Type expected, unsigned nesting, unsigned *capture) {
  Type saved = expected_type;
  expected_type = expected;
  Type result = expression(0, nesting);
  expected_type = saved;
  if (capture) *capture = origin;
  else escape(origin);
  return as_expected(result, expected);
}

static Type expected_expression(Type expected, unsigned nesting) {
  return expression_value(expected, nesting, NULL);
}

static Type recover(Type type, unsigned nesting, int method) {
  Type success = payload_type(type, SUCCESS_TAG);
  Type error = payload_type(type, FAILURE_TAG);
  size_t floor = move_floor;
  move_floor = local_count;
  size_t saved = local_count;
  Local *variable = NULL;
  if (method) {
    keyword("or_else");
    expect('(');
  } else {
    advance();
    if (error && !word("struct") && current.kind == IDENTIFIER && peek_kind() == '{') {
      variable = binding();
      variable->type = error;
      expect('{');
    }
  }
  emit(variable ? 'b' : 'c');
  if (variable) emit(local_count++);
  size_t field = reserve_length();
  if (variable) {
    while (word("let") || word("console") || word("stdout") || word("stderr")) {
      if (word("let")) {
        advance();
        declaration();
      } else {
        output();
      }
      expect(';');
    }
  }
  if (variable && (word("return") || word("fail"))) {
    statement();
  } else if (expected_expression(success, nesting + 1) != success)
    fail("C209", "Fallback must match the success type");
  if (variable) expect('}');
  if (method) expect(')');
  local_count = saved;
  move_floor = floor;
  patch_length(field, field + 2);
  return success;
}

static Type expression(unsigned precedence, unsigned nesting) {
  if (nesting > 128) fail("C105", "Expression nesting limit exceeded");
  origin = 0;
  Type type = primary(nesting);
  unsigned source = origin;
  for (;;) {
    if (type >= FIRST_ENUM && enums[type - FIRST_ENUM].method && current.kind == '(') {
      Enum *reference = &enums[type - FIRST_ENUM];
      type = call(reference->method, reference->bound, 1, nesting);
      source = origin;
      continue;
    }
    if (is_struct(type) && take('.')) {
      if (enums[type - FIRST_ENUM].name[0] && (peek_kind() == '(' || lookup_function(layout(type)))) {
        origin = source;
        type = method_call(type, 1, nesting);
        source = origin;
        continue;
      }
      unsigned index = member_index(type);
      emit('f');
      emit(index);
      type = payload_type(type, index);
      source = 0;
      continue;
    }
    int option = family(type, "Option");
    if (option || family(type, "Result")) {
      if (current.kind == '!' || current.kind == '?') {
        int propagate = current.kind == '?';
        if (propagate && (!active || !family(active->result, option ? "Option" : "Result") ||
            payload_type(active->result, FAILURE_TAG) != payload_type(type, FAILURE_TAG)))
          fail("C240", "Incompatible propagation target");
        emit(propagate ? '?' : 'u');
        advance();
        source = 0;
        type = payload_type(type, SUCCESS_TAG);
        continue;
      }
      if (option && take('.')) {
        source = 0;
        type = recover(type, nesting, 1);
        continue;
      }
      if (!precedence && word("catch")) {
        source = 0;
        type = recover(type, nesting, 0);
        continue;
      }
    }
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
    if (rank <= precedence) {
      origin = source;
      return type;
    }
    Span operator_span = current.span;
    advance();
    Type rhs = expression(rank, nesting + 1);
    if (comparison) {
      if (type != rhs || type >= FIRST_ENUM ||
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
  if (word("this")) fail("C261", "'this' must be the first parameter of an impl function");
  if (local_count == SLOTS) fail("C205", "Too many variables");
  Local *local = &locals[local_count];
  *local = (Local){0};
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

static Type transfer(Type expected, unsigned *source) {
  if (!word("move") || peek_kind() != IDENTIFIER)
    return expression_value(expected, 0, source);

  advance();
  size_t slot = 0;
  while (slot < local_count && !word(locals[slot].name)) slot++;
  if (slot == local_count) fail("C001", "Unknown variable '%s'", current.text);
  Local *owner = &locals[slot];
  require_live(owner);
  if (!is_struct(owner->type)) fail("C277", "Expected a struct variable after 'move'");
  if (!owner->group || groups[owner->group].escaped)
    fail("C278", "Cannot prove exclusive ownership of '%s'", owner->name);
  if (groups[owner->group].loop < loop_depth)
    fail("C279", "Cannot move '%s' from an outer loop scope", owner->name);
  for (size_t i = 0; i < move_floor; i++)
    if (locals[i].group == owner->group)
      fail("C280", "Cannot move '%s' across a pending expression", owner->name);
  // Any later use of an old alias proves that its lifetime overlaps this
  // transfer. This includes readonly aliases and stored bound methods.
  for (size_t i = 0; i < local_count; i++) {
    if (locals[i].group != owner->group) continue;
    locals[i].invalid = i == slot ? MOVED : LIVE_ALIAS;
  }
  emit('t');
  emit(slot);
  advance();
  if (current.kind != ';') fail("C281", "A move must transfer a whole binding");
  *source = NEW_RECORD;
  return as_expected(owner->type, expected);
}

static void declaration(void) {
  Local local = *binding();
  Type declared = take(':') ? annotation() : EMPTY;
  expect('=');
  local.type = transfer(declared, &local.group);
  if (local.group == NEW_RECORD) {
    if (group_count == LIMIT) fail("C901", "Program too large");
    local.group = ++group_count;
    groups[local.group] = (Ownership){ .loop = loop_depth };
  }
  if (declared && local.type != declared) fail("C241", "Wrong initializer type");
  locals[local_count] = local;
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
  if (!log && type != TEXT) {
    locate(argument);
    fail("C208", "write_line expects a string");
  }
  expect(')');
  expect('!');
  emit(err ? 'E' : 'W');
}

static Type annotation(void) {
  if (word("struct") && peek_kind() == '{') {
    if (++shape_depth > MAX_BLOCKS) fail("C106", "Type nesting limit exceeded");
    Type shape = anonymous_struct(0, 0);
    shape_depth--;
    return shape;
  }
  if (generic_name() || word("IoError")) uses_enums = 1;
  Type type;
  if (word("int")) type = INTEGER;
  else if (word("string")) type = TEXT;
  else if (word("bool")) type = BOOLEAN;
  else if (word("IoError")) type = IO_ERROR;
  else if (generic_name()) {
    if (++annotation_depth > MAX_TAGS) fail("C238", "Enum nesting limit exceeded");
    int option = word("Option");
    advance();
    expect('<');
    Type inner = annotation();
    Type error = EMPTY;
    if (!option) {
      expect(',');
      error = annotation();
    }
    expect('>');
    annotation_depth--;
    return standard_enum(option ? "Option" : "Result", inner, error);
  } else {
    type = enum_type();
    if (!type) fail("C213", "Expected a type");
  }
  advance();
  // A function body can also start immediately after its return type.
  if (is_struct(type) && current.kind == '{' && peek_kind() == IDENTIFIER &&
      !strcmp(lookahead.text, "readonly")) {
    advance();
    unsigned char frozen[SLOTS] = {0};
    do {
      keyword("readonly");
      unsigned index = member_index(type);
      if (frozen[index])
        fail("C274", "Repeated readonly field '%s'", variants[enums[type - FIRST_ENUM].first + index].name);
      frozen[index] = 1;
    } while (take(',') && current.kind != '}');
    expect('}');
    return intern_view(type, frozen, 0);
  }
  return type;
}

static size_t reserve_length(void) {
  size_t field = position();
  emit(0);
  emit(0);
  return field;
}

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

static Type arm_value(Type expected, unsigned nesting) {
  if (!take('{')) return expected_expression(expected, nesting + 1);
  if (++block_depth > MAX_BLOCKS) fail("C106", "Block nesting limit exceeded");
  int exits = FALLTHROUGH;
  while (word("let") || word("if") || word("loop") || word("for") ||
         word("return") || word("fail") || word("break") || word("continue") ||
         current.kind == LABEL || ((word("console") || word("stdout") || word("stderr")) && peek_kind() == '.')) {
    exits = statement();
    if (!(exits & FALLTHROUGH)) break;
  }
  Type value = EMPTY;
  if (exits & FALLTHROUGH) {
    if (current.kind == '}') fail("C244", "Expected a final value in this match arm");
    value = expected_expression(expected, nesting + 1);
  } else if (current.kind != '}') {
    fail("C214", "Unreachable statement");
  }
  expect('}');
  block_depth--;
  return value;
}

static Type match_expression(unsigned nesting) {
  advance();
  Type subject = expected_expression(EMPTY, nesting + 1);
  if (subject < FIRST_ENUM || is_struct(subject) || enums[subject - FIRST_ENUM].method) fail("C245", "Match expects an enum");
  Enum *definition = &enums[subject - FIRST_ENUM];
  expect('{');
  if (++block_depth > MAX_BLOCKS) fail("C106", "Block nesting limit exceeded");
  // The subject stays on the stack until dispatch. Each arm has its own
  // length so the VM can skip unmatched bodies without evaluating them.
  emit('j');
  size_t result_field = position();
  emit(EMPTY);
  size_t total = reserve_length();
  unsigned char seen[SLOTS] = {0};
  Type result = EMPTY;
  while (current.kind != '}') {
    size_t saved = local_count;
    Span start = current.span;
    if (current.kind != '.' && !word(definition->name))
      fail("C246", "Expected a variant of '%s'", definition->name);
    unsigned index = variant_index(subject);
    Variant *variant = &variants[definition->first + index];
    if (seen[index]) {
      locate(start);
      fail("C247", "Duplicate match arm '%s'", variant->name);
    }
    seen[index] = 1;
    emit(index);
    emit(layout(variant->payload));
    if (variant->payload) {
      expect('(');
      Local *value = binding();
      value->type = variant->payload;
      expect(')');
      emit(local_count++);
    } else if (current.kind == '(') {
      fail("C235", "This variant takes no value");
    }
    if (!take(FAT_ARROW)) fail("C110", "Expected '=>'");
    Span body = current.span;
    size_t length = reserve_length();
    Type value = arm_value(result ? result : expected_type, nesting);
    if (value && result && result != value) {
      locate(body);
      fail("C248", "Match arms must produce the same type");
    }
    if (value) result = value;
    patch_length(length, length + 2);
    local_count = saved;
    if (!take(',')) break;
  }
  for (unsigned i = 0; i < definition->count; i++) {
    if (!seen[i]) fail("C249", "Missing match arm '%s'", variants[definition->first + i].name);
  }
  expect('}');
  block_depth--;
  if (!result) result = expected_type;
  if (!result) fail("C250", "Cannot infer the type of a match without values");
  patch_byte(result_field, layout(result));
  patch_length(total, total + 2);
  return result;
}

static void pattern(void) {
  Type type = word("IoError") ? IO_ERROR : enum_type();
  unsigned index;
  int bind;
  const char *standard = NULL;
  if (type && peek_kind() == '.') {
    index = variant_index(type);
    bind = payload_type(type, index) != EMPTY;
  } else {
    int option = word("Some") || word("None");
    if (!option && !word("Ok") && !word("Err")) fail("C215", "Expected an enum variant");
    standard = option ? "Option" : "Result";
    index = word("None") || word("Err");
    bind = !word("None");
    advance();
  }
  Local value = {0};
  if (bind) {
    expect('(');
    value = *binding();
    expect(')');
  } else if (current.kind == '(') {
    fail("C235", "This variant takes no value");
  }
  expect('=');
  Type actual = expression(0, 0);
  if (standard) {
    if (!family(actual, standard)) fail("C215", "Expected %s", standard);
  } else if (actual != type) {
    fail("C237", "Pattern expects '%s'", enums[type - FIRST_ENUM].name);
  }
  Type payload = payload_type(actual, index);
  emit('m');
  emit(index);
  emit(layout(payload));
  if (bind) {
    value.type = payload;
    locals[local_count] = value;
    emit(local_count++);
  }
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
  // Both branches start with the same permissions. Only paths reaching
  // the join can invalidate later reads or expose an alias.
  typedef struct { unsigned char invalid, escaped; } State;
  State before[SLOTS], after_yes[SLOTS];
  for (size_t i = 0; i < saved; i++)
    before[i] = (State){ locals[i].invalid, groups[locals[i].group].escaped };
  int left = block();
  for (size_t i = 0; i < saved; i++) {
    after_yes[i] = (State){ locals[i].invalid, groups[locals[i].group].escaped };
    locals[i].invalid = before[i].invalid;
  }
  for (size_t i = 0; i < saved; i++) groups[locals[i].group].escaped = before[i].escaped;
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
  for (size_t i = 0; i < saved; i++) {
    Ownership *group = &groups[locals[i].group];
    if (!(right & FALLTHROUGH)) locals[i].invalid = before[i].invalid;
    if ((left & FALLTHROUGH) && after_yes[i].invalid) locals[i].invalid = after_yes[i].invalid;
    // A loop jump can carry an escaped reference past this join.
    if (!(right & (FALLTHROUGH | BROKEN | CONTINUED))) group->escaped = before[i].escaped;
    if (left & (FALLTHROUGH | BROKEN | CONTINUED)) group->escaped |= after_yes[i].escaped;
  }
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

static int field_assignment(void) {
  size_t slot = 0;
  while (slot < local_count && !word(locals[slot].name)) slot++;
  if (slot == local_count || !is_struct(locals[slot].type) || peek_kind() != '.') return 0;
  require_live(&locals[slot]);
  Type owner = locals[slot].type;
  emit('L');
  emit(slot);
  advance();
  for (;;) {
    expect('.');
    if (!is_struct(owner)) fail("C270", "Expected a struct before the field");
    Span name = current.span;
    unsigned index = member_index(owner);
    Variant *field = &variants[enums[owner - FIRST_ENUM].first + index];
    if (current.kind == '.') {
      emit('f');
      emit(index);
      owner = field->payload;
      continue;
    }
    Enum *view = &enums[owner - FIRST_ENUM];
    if (view->tracking_receiver) active->writes[index] = 1;
    if (field->readonly || view->frozen[index]) {
      locate(name);
      fail("C271", "Cannot assign to readonly field '%s'", field->name);
    }
    expect('=');
    if (expected_expression(field->payload, 0) != field->payload)
      fail("C253", "Wrong type for field '%s'", field->name);
    emit('w');
    emit(index);
    return 1;
  }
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
  if (word("return") || word("fail")) {
    exits = RETURNED;
    int failure = word("fail");
    if (failure && (!active || !active->fallible))
      fail("C242", "Use fail inside a function declared with '-> T ! E'");
    if (!active) fail("C217", "Return outside a function");
    advance();
    unsigned tag = failure ? FAILURE_TAG : SUCCESS_TAG;
    Type expected = active->fallible ? payload_type(active->result, tag) : active->result;
    unsigned source;
    Type actual = transfer(expected, &source);
    if (source != NEW_RECORD) active->fresh_result = 0;
    escape(source);
    if (actual != expected) {
      if (failure) fail("C243", "Wrong failure type");
      fail("C218", "Wrong return type");
    }
    if (active->fallible) {
      emit('Z');
      emit(layout(active->result));
      emit(tag);
    }
    emit('U');
  } else if (word("let")) {
    advance();
    declaration();
  } else if (!field_assignment()) {
    output();
  }
  expect(';');
  return exits;
}

static void function_definition(Type owner, int is_static, Access access) {
  if (function_count == SLOTS) fail("C219", "Too many functions");
  if (lookup_function(owner)) fail("C220", "Duplicate function '%s'", current.text);
  if (owner && find_member(owner) >= 0)
    fail("C257", "Method '%s' conflicts with a field", current.text);
  active = &functions[function_count];
  *active = (Function){ .owner = owner, .restricted = access == PRIVATE_ACCESS };
  identifier(active->name);
  size_t saved = local_count;
  Local outer[SLOTS];
  memcpy(outer, locals, saved * sizeof(Local));
  local_count = 0;
  expect('(');
  active->receiver = owner && !is_static;
  if (active->receiver && !word("this"))
    fail("C264", "Expected 'this' first in '%s' or declare 'static fn'", active->name);
  if (is_static && word("this"))
    fail("C265", "A static function cannot receive 'this'");
  if (!take(')')) {
    do {
      if (local_count == 255) fail("C221", "Too many parameters");
      Local *parameter = &locals[local_count];
      if (!local_count && active->receiver) {
        *parameter = (Local){0};
        identifier(parameter->name);
        if (current.kind == ':') fail("C262", "The type of 'this' is inferred from impl");
        // Preserve the origin of inferred aliases while checking the body.
        unsigned char frozen[SLOTS] = {0};
        parameter->type = intern_view(owner, frozen, 1);
      } else {
        parameter = binding();
        expect(':');
        parameter->type = annotation();
      }
      active->parameters[local_count++] = parameter->type;
    } while (take(','));
    expect(')');
  }
  active->count = local_count;
  if (!take(ARROW)) fail("C107", "Expected '->'");
  active->result = annotation();
  active->fresh_result = is_struct(active->result);
  active->fallible = take('!');
  if (active->fallible) {
    active->fresh_result = 0;
    Type error = annotation();
    active->result = standard_enum("Result", active->result, error);
  }
  emit('D');
  emit(function_count++);
  emit(local_count);
  for (size_t i = 0; i < local_count; i++) emit(layout(locals[i].type));
  emit(layout(active->result));
  size_t body = reserve_length();
  if (block() & FALLTHROUGH) fail("C222", "Missing return in '%s'", active->name);
  patch_length(body, body + 2);
  if (active->receiver) {
    Enum *record = &enums[owner - FIRST_ENUM];
    for (unsigned i = 0; i < record->count; i++)
      if (active->writes[i] && active->recursive_limits[i])
        fail("C272", "Method '%s' requires write access to '%s'", active->name,
             variants[record->first + i].name);
  }
  active = NULL;
  local_count = saved;
  memcpy(locals, outer, saved * sizeof(Local));
}

void compile_script(FILE *source) {
  local_count = function_count = block_depth = loop_depth = 0;
  group_count = origin = move_floor = 0;
  enum_count = variant_count = pending_count = 0;
  annotation_depth = shape_depth = 0;
  expected_type = EMPTY;
  standard_types();
  uses_enums = 0;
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
    } else if (word("enum") || word("struct")) {
      int record = word("struct");
      advance();
      type_definition(record);
    } else if (word("fn")) {
      advance();
      function_definition(EMPTY, 0, DEFAULT_ACCESS);
    } else if (word("impl")) {
      advance();
      Type owner = enum_type();
      if (!is_struct(owner)) fail("C258", "Expected a named struct after 'impl'");
      advance();
      expect('{');
      while (!take('}')) {
        Access access = access_modifier();
        int is_static = word("static");
        if (is_static) advance();
        keyword("fn");
        function_definition(owner, is_static, access);
      }
    } else {
      reachable = statement() & FALLTHROUGH;
    }
  }
  if (enum_count > STANDARD_TYPES || uses_enums) emit_types();
}
