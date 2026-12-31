#include "internal.h"
#include "lexer.h"
#include <limits.h>
#include <string.h>

typedef struct {
  const char *name;
  Type result, owner;
  Type references[2];  // Unbound and bound method reference types.
  // Indexed by field of the owner.
  unsigned char *writes, *recursive_limits;
  int fresh_result, receiver, restricted, fallible;
  Type *parameters;
  size_t count;
  Region body;
} Function;

typedef struct {
  const char *name;
  Type payload;
  int restricted, readonly;
} Variant;

typedef enum { ENUM, OPTION, RESULT, RECORD, METHOD } Kind;

// Anonymous records and method references have an empty name.
typedef struct {
  const char *name;
  Kind kind;
  Variant *members;
  unsigned count;
  unsigned depth;
  uint32_t shape_hash;
  // A view of base adds permissions but keeps its record layout.
  Type base;
  int tracking_receiver;
  unsigned char *frozen;
  unsigned method;
  int bound;
} Definition;

enum { STANDARD_TYPES = LINE_RESULT - FIRST_ENUM + 1 };
static Definition **types;
static size_t type_count, type_capacity;
static Function **functions;
static size_t function_count, function_capacity;
static Function *active;

static struct Loop {
  const char *name;
  int has_break;
} loops[MAX_BLOCKS];
static unsigned loop_depth;

typedef struct {
  const char *name;
  Type type;
  unsigned group;
  unsigned char invalid;
} Local;

static Local *locals;
static size_t local_count, local_capacity;

// A group tracks the identity of a fresh local record across inferred
// aliases and bound methods. Zero means its provenance is unknown.
enum { MOVED = 1, LIVE_ALIAS = 2 };
#define NEW_RECORD UINT_MAX
typedef struct {
  unsigned loop;
  int escaped;
} Ownership;

static Ownership *groups;
static size_t group_count, group_capacity;
static unsigned origin;
static size_t move_floor;

static int input_enabled, output_enabled, error_enabled, console_enabled;
static Type expected_type;
static int uses_types;
static Region *region;

static int same(const char *a, const char *b) {
  return !strcmp(a, b);
}

static Definition *definition(Type type) {
  return types[type - FIRST_ENUM];
}

static int has_kind(Type type, Kind kind) {
  return type >= FIRST_ENUM && definition(type)->kind == kind;
}

static int is_struct(Type type) {
  return has_kind(type, RECORD);
}

static int is_failure(Type type) {
  return has_kind(type, OPTION) || has_kind(type, RESULT);
}

// The VM always uses the original record layout and shares its storage.
static Type layout(Type type) {
  return type >= FIRST_ENUM && definition(type)->base ? definition(type)->base : type;
}

static Instruction *emit(Operation op, Type type, Span span) {
  Instruction *instruction = allocate(sizeof *instruction);
  instruction->op = op;
  instruction->type = layout(type);
  instruction->span = span;
  if (region->last) region->last->next = instruction;
  else region->first = instruction;
  region->last = instruction;
  return instruction;
}

static Region *enter(Region *inner) {
  Region *outer = region;
  region = inner;
  return outer;
}

static Type expression(const Expr *expr);
static Type expression_value(const Expr *expr, Type expected, unsigned *capture);
static int statement(const Statement *node);
static int block(const Block *node);

static Type expected_expression(const Expr *expr, Type expected) {
  return expression_value(expr, expected, NULL);
}

static void require_live(const Local *local, Span span) {
  if (local->invalid == MOVED) fail_at(span, "C275", "Use of moved variable '%s'", local->name);
  if (local->invalid == LIVE_ALIAS) fail_at(span, "C276", "Alias '%s' is still used after move", local->name);
}

static void escape(unsigned group) {
  if (group && group != NEW_RECORD) groups[group].escaped = 1;
}

static size_t find_local(const char *name) {
  size_t slot = 0;
  while (slot < local_count && !same(name, locals[slot].name)) slot++;
  return slot;
}

static Local binding(Name name) {
  if (same(name.text, "this"))
    fail_at(name.span, "C261", "'this' must be the first parameter of an impl function");
  if (find_local(name.text) < local_count) fail_at(name.span, "C206", "Duplicate variable '%s'", name.text);
  return (Local){ .name = name.text };
}

static unsigned add_local(Local local) {
  APPEND(locals, local_count, local_capacity, local);
  return local_count - 1;
}

static Type register_type(Definition value) {
  Definition *copy = allocate(sizeof *copy);
  *copy = value;
  APPEND(types, type_count, type_capacity, copy);
  return FIRST_ENUM + type_count - 1;
}

static Type standard_enum(Kind kind, Type success, Type failure, Span span) {
  for (size_t i = 0; i < type_count; i++)
    if (types[i]->kind == kind && types[i]->members[SUCCESS_TAG].payload == success &&
        types[i]->members[FAILURE_TAG].payload == failure) return FIRST_ENUM + i;
  unsigned depth = 1;
  if (success >= FIRST_ENUM) depth += definition(success)->depth;
  if (failure >= FIRST_ENUM && depth <= definition(failure)->depth)
    depth = definition(failure)->depth + 1;
  if (depth > MAX_TAGS) fail_at(span, "C238", "Enum nesting limit exceeded");
  int option = kind == OPTION;
  Variant *members = allocate(2 * sizeof *members);
  members[SUCCESS_TAG] = (Variant){ .name = option ? "Some" : "Ok", .payload = success };
  members[FAILURE_TAG] = (Variant){ .name = option ? "None" : "Err", .payload = failure };
  return register_type((Definition){ .name = option ? "Option" : "Result", .kind = kind,
                                     .members = members, .count = 2, .depth = depth });
}

static void standard_types(void) {
  Span none = {0};
  standard_enum(OPTION, TEXT, EMPTY, none);
  Variant *read = allocate(sizeof *read);
  *read = (Variant){ .name = "Read", .payload = TEXT };
  register_type((Definition){ .name = "IoError", .members = read, .count = 1, .depth = 1 });
  standard_enum(RESULT, LINE_OPTION, IO_ERROR, none);
}

static Type named_type(Name name) {
  if (same(name.text, "Self")) {
    if (!active || !active->owner) fail_at(name.span, "C266", "'Self' requires an enclosing impl");
    return active->owner;
  }
  for (size_t i = STANDARD_TYPES; i < type_count; i++)
    if (same(name.text, types[i]->name) && types[i]->kind != OPTION && types[i]->kind != RESULT)
      return FIRST_ENUM + i;
  return EMPTY;
}

static int inside_impl(Type owner) {
  return active && active->owner == layout(owner);
}

static int find_member(Type type, const char *name) {
  Definition *owner = definition(type);
  for (unsigned i = 0; i < owner->count; i++)
    if (same(name, owner->members[i].name)) return i;
  return -1;
}

static unsigned member_index(Type type, Name name) {
  Definition *owner = definition(type);
  int index = find_member(type, name.text);
  if (index >= 0) {
    if (owner->members[index].restricted && !inside_impl(type))
      fail_at(name.span, "C267", "Field '%s' is private to '%s'", name.text, owner->name);
    return index;
  }
  if (owner->kind != RECORD) fail_at(name.span, "C233", "Unknown variant of '%s'", owner->name);
  if (!*owner->name) fail_at(name.span, "C251", "Unknown field '%s' of anonymous struct", name.text);
  fail_at(name.span, "C251", "Unknown field '%s' of '%s'", name.text, owner->name);
}

static Type payload_type(Type type, unsigned index) {
  return definition(type)->members[index].payload;
}

static Type intern_view(Type owner, const unsigned char *frozen, int tracking) {
  Definition *base = definition(owner);
  for (size_t i = STANDARD_TYPES; i < type_count; i++)
    if (types[i]->base == owner && types[i]->tracking_receiver == tracking &&
        !memcmp(types[i]->frozen, frozen, base->count)) return FIRST_ENUM + i;
  Definition view = *base;
  view.base = owner;
  view.tracking_receiver = tracking;
  view.frozen = allocate(base->count);
  memcpy(view.frozen, frozen, base->count);
  return register_type(view);
}

static Type intern_shape(const Variant *fields, unsigned count) {
  // FNV-1a filters candidates. Only exact signatures share a layout.
  uint32_t hash = 2166136261u;
  for (unsigned i = 0; i < count; i++) {
    const unsigned char *name = (const unsigned char *)fields[i].name;
    while (*name) hash = (hash ^ *name++) * 16777619u;
    hash = (hash ^ fields[i].payload) * 16777619u;
  }
  for (size_t i = STANDARD_TYPES; i < type_count; i++) {
    Definition *candidate = types[i];
    if (candidate->kind != RECORD || *candidate->name || candidate->base ||
        candidate->count != count || candidate->shape_hash != hash) continue;
    unsigned j = 0;
    while (j < count && candidate->members[j].payload == fields[j].payload &&
           same(candidate->members[j].name, fields[j].name)) j++;
    if (j == count) return FIRST_ENUM + i;
  }
  Variant *members = allocate(count * sizeof *members);
  memcpy(members, fields, count * sizeof *members);
  return register_type((Definition){ .name = "", .kind = RECORD, .members = members,
                                     .count = count, .shape_hash = hash });
}

// Sort the layout by name and keep the source position of every field.
static void insert_field(Variant *fields, unsigned *order, unsigned count, Name name) {
  if (count == 255) fail_at(name.span, "C230", "Too many fields");
  unsigned index = 0;
  while (index < count && strcmp(fields[index].name, name.text) < 0) index++;
  if (index < count && same(fields[index].name, name.text))
    fail_at(name.span, "C252", "Duplicate field '%s'", name.text);
  memmove(fields + index + 1, fields + index, (count - index) * sizeof *fields);
  for (unsigned i = 0; i < count; i++)
    if (order[i] >= index) order[i]++;
  order[count] = index;
  fields[index] = (Variant){ .name = name.text };
}

static Type annotation(const TypeNode *node) {
  Name name = node->name;
  if (node->kind == TYPE_SHAPE) {
    Variant *fields = allocate(node->member_count * sizeof *fields);
    unsigned *order = allocate(node->member_count * sizeof *order);
    for (unsigned i = 0; i < node->member_count; i++) {
      insert_field(fields, order, i, node->members[i].name);
      Type type = annotation(node->members[i].type);
      fields[order[i]].payload = type;
    }
    return intern_shape(fields, node->member_count);
  }
  if (node->kind == TYPE_FAMILY) {
    uses_types = 1;
    Type success = annotation(node->arguments[0]);
    Type failure = node->arguments[1] ? annotation(node->arguments[1]) : EMPTY;
    return standard_enum(node->arguments[1] ? RESULT : OPTION, success, failure, name.after);
  }
  if (same(name.text, "int")) return INTEGER;
  if (same(name.text, "string")) return TEXT;
  if (same(name.text, "bool")) return BOOLEAN;
  if (same(name.text, "IoError")) {
    uses_types = 1;
    return IO_ERROR;
  }
  Type type = named_type(name);
  if (!type) fail_at(name.span, "C213", "Expected a type");
  if (!node->frozen_count) return type;
  if (!is_struct(type)) fail_at(name.after, "C270", "Expected a struct before readonly fields");
  unsigned char *frozen = allocate(definition(type)->count);
  for (size_t i = 0; i < node->frozen_count; i++) {
    Name field = node->frozen[i];
    unsigned index = member_index(type, field);
    if (frozen[index]) fail_at(field.after, "C274", "Repeated readonly field '%s'", field.text);
    frozen[index] = 1;
  }
  return intern_view(type, frozen, 0);
}

static void type_definition(const Item *item) {
  Name name = item->name;
  static const char *const reserved[] = { "int", "bool", "string", "Option", "Result", "IoError" };
  int duplicate = named_type(name) != EMPTY;
  for (size_t i = 0; i < sizeof reserved / sizeof *reserved; i++) duplicate |= same(name.text, reserved[i]);
  if (duplicate) fail_at(name.span, "C229", "Duplicate type '%s'", name.text);
  // Generic annotations can register types before these members are published.
  Definition type = { .name = name.text, .kind = item->record ? RECORD : ENUM, .depth = !item->record };
  type.members = allocate(item->member_count * sizeof(Variant));
  for (size_t i = 0; i < item->member_count; i++) {
    const Member *member = &item->members[i];
    if (type.count == 255) fail_at(member->name.span, "C230", "Too many variants");
    for (unsigned j = 0; j < type.count; j++)
      if (same(member->name.text, type.members[j].name))
        fail_at(member->name.span, item->record ? "C252" : "C231", "Duplicate %s '%s'",
                item->record ? "field" : "variant", member->name.text);
    Type payload = member->type ? annotation(member->type) : EMPTY;
    if (!item->record && payload >= FIRST_ENUM) {
      unsigned depth = definition(payload)->depth + 1;
      if (depth > MAX_TAGS) fail_at(member->name.after, "C238", "Enum nesting limit exceeded");
      if (depth > type.depth) type.depth = depth;
    }
    type.members[type.count++] = (Variant){ .name = member->name.text, .payload = payload,
                                            .restricted = member->is_private, .readonly = member->readonly };
  }
  register_type(type);
}

static Function *find_function(Type owner, const char *name, unsigned *index) {
  for (size_t i = 0; i < function_count; i++)
    if (functions[i]->owner == owner && same(name, functions[i]->name)) {
      if (index) *index = i;
      return functions[i];
    }
  return NULL;
}

// Writes through this and its aliases are part of the method's contract.
// Check it when capturing the method as well as when calling it directly.
static void check_receiver(Type type, Function *method, Span span) {
  Definition *view = definition(type);
  for (unsigned i = 0; i < view->count; i++) {
    int frozen = view->frozen && view->frozen[i];
    // Recursive calls can appear before the last assignment in this body.
    if (method == active && frozen) method->recursive_limits[i] = 1;
    if (!method->writes[i]) continue;
    if (frozen)
      fail_at(span, "C272", "Method '%s' requires write access to '%s'", method->name, view->members[i].name);
    if (view->tracking_receiver) active->writes[i] = 1;
  }
}

static Type as_expected(Type result, Type expected, Span span) {
  if (result == expected || !is_struct(result) || layout(result) != layout(expected)) return result;
  Definition *source = definition(result);
  Definition *target = definition(expected);
  for (unsigned i = 0; i < source->count; i++) {
    if (target->frozen && target->frozen[i]) continue;
    Variant *field = &source->members[i];
    if (source->frozen && source->frozen[i])
      fail_at(span, "C273", "Cannot restore write access to field '%s'", field->name);
    // Returning or passing an alias grants the callee the target permissions.
    if (source->tracking_receiver && !field->readonly) active->writes[i] = 1;
  }
  return expected;
}

static Type expression_value(const Expr *expr, Type expected, unsigned *capture) {
  Type saved = expected_type;
  expected_type = expected;
  Type result = expression(expr);
  expected_type = saved;
  if (capture) *capture = origin;
  else escape(origin);
  return as_expected(result, expected, expr->after);
}

// Postfix and binary chains lean left. Visiting them as a list keeps long
// chains off the C stack. The next node may complete the current one.
typedef struct {
  const Expr **nodes;
  size_t count, next;
} Chain;

static const Expr *upcoming(const Chain *chain, ExprKind kind) {
  if (chain->next == chain->count || chain->nodes[chain->next]->kind != kind) return NULL;
  return chain->nodes[chain->next];
}

static const Expr *require(Chain *chain, ExprKind kind, Span span, char expected) {
  const Expr *next = upcoming(chain, kind);
  if (!next) fail_at(span, "C100", "Expected '%c'", expected);
  chain->next++;
  return next;
}

static Span unexpected_argument(const Expr *node, size_t index) {
  return index ? node->arguments[index - 1]->after : node->arguments[0]->start;
}

static const Expr *only_argument(const Expr *node) {
  if (!node->argument_count) fail_at(node->close, "C104", "Expected an expression");
  if (node->argument_count > 1) fail_at(unexpected_argument(node, 1), "C100", "Expected ')'");
  return node->arguments[0];
}

static Type call(unsigned index, const Expr *node, int bound, int indirect) {
  Function *fn = functions[index];
  unsigned receiver_group = bound ? origin : 0;
  // A bound call already has its receiver on the operand stack.
  size_t first = bound ? 1 : 0;
  // With a single reference input, no global variables and a scalar
  // return, the callee has nowhere else to store that object's identity.
  unsigned references = bound;
  for (size_t i = first; i < fn->count; i++) references += fn->parameters[i] >= FIRST_ENUM;
  int borrows = references == 1 && fn->result < FIRST_ENUM;
  if (bound && !borrows) escape(receiver_group);
  for (size_t i = first; i < fn->count; i++) {
    if (i - first >= node->argument_count) {
      if (i == first) fail_at(node->close, "C104", "Expected an expression");
      fail_at(node->close, "C100", "Expected ','");
    }
    const Expr *argument = node->arguments[i - first];
    unsigned group;
    Type expected = fn->parameters[i];
    int receiver = !i && fn->receiver;
    Type actual = expression_value(argument, receiver ? EMPTY : expected, &group);
    if (!borrows) escape(group);
    if (receiver) {
      if (layout(actual) == fn->owner) {
        check_receiver(actual, fn, argument->after);
        continue;
      }
    } else if (actual == expected) {
      continue;
    }
    fail_at(argument->after, "C210", "Wrong type for argument %zu of '%s'", i + 1 - first, fn->name);
  }
  if (node->argument_count > fn->count - first) {
    Span span = unexpected_argument(node, fn->count - first);
    if (indirect && bound) fail_at(span, "C263", "Bound method '%s' already has a receiver", fn->name);
    fail_at(span, "C100", "Expected ')'");
  }
  emit(indirect ? IR_CALL_REFERENCE : IR_CALL, fn->result, node->mark)->index = indirect ? fn->count - first : index;
  origin = fn->fresh_result && fn != active ? NEW_RECORD : 0;
  return fn->result;
}

static Type method_call(Type receiver, Name name, int bound, Chain *chain) {
  Type owner = layout(receiver);
  Definition *type = definition(owner);
  unsigned index;
  Function *method = find_function(owner, name.text, &index);
  if (!method) fail_at(name.span, "C256", "Unknown method '%s' of '%s'", name.text, type->name);
  if (method->restricted && !inside_impl(owner))
    fail_at(name.span, "C269", "Method '%s' is private to '%s'", name.text, type->name);
  if (bound && !method->receiver)
    fail_at(name.span, "C259", "Call '%s.%s' on the type", type->name, name.text);
  if (bound) check_receiver(receiver, method, name.span);
  const Expr *arguments = upcoming(chain, EXPR_CALL);
  if (arguments) {
    chain->next++;
    return call(index, arguments, bound, 0);
  }
  // Keep bound and unbound references distinct even for the same method.
  Type *reference = &method->references[bound];
  if (!*reference)
    *reference = register_type((Definition){ .name = "", .kind = METHOD, .method = index, .bound = bound });
  Instruction *instruction = emit(IR_METHOD, *reference, name.span);
  instruction->index = index;
  instruction->flag = bound;
  return *reference;
}

static Type construct(Type type, unsigned tag, Span span) {
  emit(IR_VARIANT, type, span)->index = tag;
  return type;
}

static Type constructor(Type type, Chain *chain, Span after) {
  Name name = require(chain, EXPR_MEMBER, after, '.')->name;
  unsigned tag = member_index(type, name);
  Type payload = payload_type(type, tag);
  if (payload) {
    const Expr *argument = only_argument(require(chain, EXPR_CALL, name.after, '('));
    if (expected_expression(argument, payload) != payload)
      fail_at(argument->after, "C234", "Wrong variant payload type");
  } else if (upcoming(chain, EXPR_CALL)) {
    fail_at(name.after, "C235", "This variant takes no value");
  }
  return construct(type, tag, name.span);
}

static Type standard_constructor(const Expr *node, Chain *chain) {
  uses_types = 1;
  const char *name = node->name.text;
  Kind kind = same(name, "Some") || same(name, "None") ? OPTION : RESULT;
  unsigned tag = same(name, "None") || same(name, "Err");
  Type type = expected_type;
  Type payload = EMPTY;
  Span after = node->name.after;
  if (kind != OPTION || !tag) {
    const Expr *arguments = require(chain, EXPR_CALL, after, '(');
    after = arguments->after;
    payload = expected_expression(only_argument(arguments), has_kind(type, kind) ? payload_type(type, tag) : EMPTY);
  } else if (upcoming(chain, EXPR_CALL)) {
    fail_at(after, "C235", "This variant takes no value");
  }
  if (kind == OPTION && !tag) type = standard_enum(OPTION, payload, EMPTY, after);
  else if (!has_kind(type, kind)) fail_at(after, "C239", "Specify the enum type or use a typed return");
  if (payload_type(type, tag) != payload) fail_at(after, "C234", "Wrong variant payload type");
  return construct(type, tag, node->name.span);
}

static Type struct_literal(Type type, const Expr *node) {
  Definition *record = definition(type);
  if (!inside_impl(type)) {
    for (unsigned i = 0; i < record->count; i++)
      if (record->members[i].restricted)
        fail_at(node->start, "C268", "Only impl %s can construct this struct", record->name);
  }
  unsigned *order = allocate(node->field_count * sizeof *order);
  unsigned char *seen = allocate(record->count);
  for (size_t i = 0; i < node->field_count; i++) {
    const FieldValue *value = &node->fields[i];
    unsigned index = member_index(type, value->name);
    Variant *field = &record->members[index];
    if (seen[index]) fail_at(value->name.after, "C252", "Duplicate field '%s'", field->name);
    seen[index] = 1;
    order[i] = index;
    if (expected_expression(value->value, field->payload) != field->payload)
      fail_at(value->value->after, "C253", "Wrong type for field '%s'", field->name);
  }
  for (unsigned i = 0; i < record->count; i++)
    if (!seen[i]) fail_at(node->close, "C254", "Missing field '%s'", record->members[i].name);
  Instruction *instruction = emit(IR_STRUCT, type, node->start);
  instruction->order = order;
  instruction->count = node->field_count;
  return type;
}

static Type anonymous_literal(const Expr *node) {
  Variant *fields = allocate(node->field_count * sizeof *fields);
  unsigned *order = allocate(node->field_count * sizeof *order);
  Type context = expected_type;
  for (unsigned i = 0; i < node->field_count; i++) {
    const FieldValue *value = &node->fields[i];
    insert_field(fields, order, i, value->name);
    Type hint = EMPTY;
    if (is_struct(context)) {
      int index = find_member(context, value->name.text);
      if (index >= 0) hint = payload_type(context, index);
    }
    Type payload = expected_expression(value->value, hint);
    fields[order[i]].payload = payload;
  }
  Type type = intern_shape(fields, node->field_count);
  Instruction *instruction = emit(IR_STRUCT, type, node->start);
  instruction->order = order;
  instruction->count = node->field_count;
  return type;
}

static Type arm_value(const Body *body, Type expected) {
  int exits = FALLTHROUGH;
  for (size_t i = 0; i < body->count; i++) {
    if (!(exits & FALLTHROUGH)) fail_at(body->statements[i]->start, "C214", "Unreachable statement");
    exits = statement(body->statements[i]);
  }
  if (!(exits & FALLTHROUGH)) {
    if (body->value) fail_at(body->value->start, "C214", "Unreachable statement");
    return EMPTY;
  }
  if (!body->value) fail_at(body->close, "C244", "Expected a final value in this match arm");
  return expected_expression(body->value, expected);
}

static Type match_expression(const Expr *node) {
  Type subject = expected_expression(node->right, EMPTY);
  if (subject < FIRST_ENUM || is_struct(subject) || has_kind(subject, METHOD))
    fail_at(node->right->after, "C245", "Match expects an enum");
  Definition *type = definition(subject);
  Instruction *instruction = emit(IR_MATCH, EMPTY, node->start);
  instruction->cases = allocate(type->count * sizeof(Case));
  unsigned char *seen = allocate(type->count);
  Type result = EMPTY;
  for (size_t i = 0; i < node->arm_count; i++) {
    const Pattern *pattern = &node->arms[i].pattern;
    const Body *body = &node->arms[i].body;
    if (pattern->qualifier.text && !same(pattern->qualifier.text, type->name))
      fail_at(pattern->start, "C246", "Expected a variant of '%s'", type->name);
    unsigned tag = member_index(subject, pattern->variant);
    Variant *variant = &type->members[tag];
    if (seen[tag]) fail_at(pattern->start, "C247", "Duplicate match arm '%s'", variant->name);
    seen[tag] = 1;
    size_t saved = local_count;
    Case *arm = &instruction->cases[instruction->count++];
    *arm = (Case){ .tag = tag, .payload = layout(variant->payload) };
    if (variant->payload) {
      if (!pattern->binding.text) fail_at(pattern->open, "C100", "Expected '('");
      Local value = binding(pattern->binding);
      value.type = variant->payload;
      arm->slot = add_local(value);
    } else if (pattern->binding.text) {
      fail_at(pattern->open, "C235", "This variant takes no value");
    }
    Region *outer = enter(&arm->body);
    Type value = arm_value(body, result ? result : expected_type);
    region = outer;
    if (value && result && result != value)
      fail_at(body->start, "C248", "Match arms must produce the same type");
    if (value) result = value;
    local_count = saved;
  }
  for (unsigned i = 0; i < type->count; i++)
    if (!seen[i]) fail_at(node->close, "C249", "Missing match arm '%s'", type->members[i].name);
  if (!result) result = expected_type;
  if (!result) fail_at(node->after, "C250", "Cannot infer the type of a match without values");
  instruction->type = layout(result);
  return result;
}

static Type fresh(Type type) {
  origin = NEW_RECORD;
  return type;
}

static Type name_expression(const Expr *node, Chain *chain) {
  Name name = node->name;
  int member = upcoming(chain, EXPR_MEMBER) != NULL;
  if (member && same(name.text, "IoError")) {
    uses_types = 1;
    return constructor(IO_ERROR, chain, name.after);
  }
  if (same(name.text, "Some") || same(name.text, "None") || same(name.text, "Ok") || same(name.text, "Err"))
    return standard_constructor(node, chain);
  if (input_enabled && same(name.text, "stdin")) {
    Name method = require(chain, EXPR_MEMBER, name.after, '.')->name;
    if (!same(method.text, "read_line")) fail_at(method.span, "C102", "Expected 'read_line'");
    const Expr *arguments = require(chain, EXPR_CALL, method.after, '(');
    if (arguments->argument_count) fail_at(unexpected_argument(arguments, 0), "C100", "Expected ')'");
    require(chain, EXPR_AWAIT, arguments->after, '.');
    uses_types = 1;
    emit(IR_READ_LINE, LINE_RESULT, name.span);
    return LINE_RESULT;
  }
  Type named = named_type(name);
  if (named && member) {
    if (!is_struct(named)) return constructor(named, chain, name.after);
    return method_call(named, require(chain, EXPR_MEMBER, name.after, '.')->name, 0, chain);
  }
  unsigned index;
  const Expr *arguments = upcoming(chain, EXPR_CALL);
  if (arguments && find_function(EMPTY, name.text, &index)) {
    chain->next++;
    return call(index, arguments, 0, 0);
  }
  size_t slot = find_local(name.text);
  if (slot < local_count) {
    require_live(&locals[slot], name.span);
    origin = locals[slot].group;
    emit(IR_GET, locals[slot].type, name.span)->index = slot;
    return locals[slot].type;
  }
  if (same(name.text, "this")) fail_at(name.span, "C260", "No 'this' receiver in this function");
  fail_at(name.span, "C001", "Unknown variable '%s'", name.text);
}

static Type primary(const Expr *node, Chain *chain) {
  switch (node->kind) {
    case EXPR_INTEGER:
      emit(IR_INTEGER, INTEGER, node->start)->number = node->number;
      return INTEGER;
    case EXPR_TEXT:
      emit(IR_TEXT, TEXT, node->start)->text = node->text;
      return TEXT;
    case EXPR_BOOLEAN:
      emit(IR_BOOLEAN, BOOLEAN, node->start)->number = node->number;
      return BOOLEAN;
    case EXPR_TYPE:
      return constructor(annotation(node->type), chain, node->type->name.after);
    case EXPR_STRUCT: {
      if (!node->name.text) return fresh(anonymous_literal(node));
      Type type = named_type(node->name);
      if (!is_struct(type)) fail_at(node->start, "C001", "Unknown variable '%s'", node->name.text);
      return fresh(struct_literal(type, node));
    }
    case EXPR_MATCH: {
      size_t outer = move_floor;
      move_floor = local_count;
      Type result = match_expression(node);
      move_floor = outer;
      origin = 0;
      return result;
    }
    default:
      return name_expression(node, chain);
  }
}

static Type recover(Type type, const Expr *node, const Body *body, Name error_name) {
  Type success = payload_type(type, SUCCESS_TAG);
  Type error = payload_type(type, FAILURE_TAG);
  size_t floor = move_floor, saved = local_count;
  move_floor = local_count;
  Instruction *instruction = emit(IR_RECOVER, success, node->mark);
  if (error_name.text) {
    if (!error) fail_at(error_name.span, "C001", "Unknown variable '%s'", error_name.text);
    Local variable = binding(error_name);
    variable.type = error;
    instruction->flag = 1;
    instruction->index = add_local(variable);
  }
  Region *outer = enter(&instruction->body);
  for (size_t i = 0; i < body->count; i++) statement(body->statements[i]);
  if (body->value && expected_expression(body->value, success) != success)
    fail_at(body->value->after, "C209", "Fallback must match the success type");
  region = outer;
  local_count = saved;
  move_floor = floor;
  return success;
}

static Type binary(Type left, const Expr *node) {
  Type right = expression(node->right);
  int integers = left == INTEGER && right == INTEGER;
  Operation op;
  switch (node->operator) {
    case '+': op = IR_ADD; break;
    case '-': op = IR_SUBTRACT; break;
    case '*': op = IR_MULTIPLY; break;
    case EQUAL: op = IR_EQUAL; break;
    case DIFFERENT: op = IR_DIFFERENT; break;
    case '<': op = IR_LESS; break;
    case '>': op = IR_GREATER; break;
    case LESS_EQUAL: op = IR_LESS_EQUAL; break;
    default: op = IR_GREATER_EQUAL; break;
  }
  if (op < IR_EQUAL) {
    if (!integers) fail_at(node->mark, "C204", "Operator '%c' expects integer operands", node->operator);
    emit(op, INTEGER, node->mark);
    return INTEGER;
  }
  if (left != right || left >= FIRST_ENUM || (!integers && op != IR_EQUAL && op != IR_DIFFERENT))
    fail_at(node->mark, "C211", "Incompatible comparison operands");
  emit(op, BOOLEAN, node->mark);
  return BOOLEAN;
}

static Type unwrap(Type type, const Expr *node) {
  int propagate = node->kind == EXPR_PROPAGATE;
  if (!is_failure(type)) fail_at(node->mark, "C282", "Expected an Option or Result");
  if (propagate && (!active || !has_kind(active->result, definition(type)->kind) ||
                    payload_type(active->result, FAILURE_TAG) != payload_type(type, FAILURE_TAG)))
    fail_at(node->mark, "C240", "Incompatible propagation target");
  Type success = payload_type(type, SUCCESS_TAG);
  emit(propagate ? IR_PROPAGATE : IR_UNWRAP, success, node->mark);
  return success;
}

static Type member(Type type, const Expr *node, Chain *chain) {
  Name name = node->name;
  if (is_struct(type)) {
    if (*definition(type)->name &&
        (upcoming(chain, EXPR_CALL) || find_function(layout(type), name.text, NULL)))
      return method_call(type, name, 1, chain);
    unsigned index = member_index(type, name);
    Type field = payload_type(type, index);
    emit(IR_FIELD, field, name.span)->index = index;
    origin = 0;
    return field;
  }
  if (!has_kind(type, OPTION)) fail_at(name.span, "C270", "Expected a struct before the field");
  if (!same(name.text, "or_else")) fail_at(name.span, "C102", "Expected 'or_else'");
  const Expr *arguments = require(chain, EXPR_CALL, name.after, '(');
  Body body = { .value = (Expr *)only_argument(arguments) };
  Type result = recover(type, node, &body, (Name){0});
  origin = 0;
  return result;
}

static Type expression(const Expr *expr) {
  Chain chain = { .count = 1 };
  for (const Expr *node = expr; node->left; node = node->left) chain.count++;
  chain.nodes = allocate(chain.count * sizeof *chain.nodes);
  size_t position = chain.count;
  for (const Expr *node = expr; node; node = node->left) chain.nodes[--position] = node;
  chain.next = 1;
  origin = 0;
  Type type = primary(chain.nodes[0], &chain);
  while (chain.next < chain.count) {
    const Expr *node = chain.nodes[chain.next++];
    unsigned source = origin;
    switch (node->kind) {
      case EXPR_MEMBER:
        type = member(type, node, &chain);
        break;
      case EXPR_CALL:
        if (!has_kind(type, METHOD)) fail_at(node->mark, "C283", "Expected a function before the arguments");
        type = call(definition(type)->method, node, definition(type)->bound, 1);
        break;
      case EXPR_UNWRAP:
      case EXPR_PROPAGATE:
        type = unwrap(type, node);
        origin = 0;
        break;
      case EXPR_CATCH:
        if (!is_failure(type)) fail_at(node->mark, "C282", "Expected an Option or Result");
        type = recover(type, node, &node->body, node->name);
        origin = 0;
        break;
      case EXPR_BINARY:
        type = binary(type, node);
        origin = source;
        break;
      default:
        fail_at(node->mark, "C284", "Only stdin.read_line() supports '.await'");
    }
  }
  return type;
}

static Type transfer(const Statement *node, Type expected, unsigned *source) {
  if (!node->moved.text) return expression_value(node->value, expected, source);
  Name name = node->moved;
  size_t slot = find_local(name.text);
  if (slot == local_count) fail_at(name.span, "C001", "Unknown variable '%s'", name.text);
  Local *owner = &locals[slot];
  require_live(owner, name.span);
  if (!is_struct(owner->type)) fail_at(name.span, "C277", "Expected a struct variable after 'move'");
  if (!owner->group || groups[owner->group].escaped)
    fail_at(name.span, "C278", "Cannot prove exclusive ownership of '%s'", name.text);
  if (groups[owner->group].loop < loop_depth)
    fail_at(name.span, "C279", "Cannot move '%s' from an outer loop scope", name.text);
  for (size_t i = 0; i < move_floor; i++)
    if (locals[i].group == owner->group)
      fail_at(name.span, "C280", "Cannot move '%s' across a pending expression", name.text);
  // Any later use of an old alias proves that its lifetime overlaps this
  // transfer. This includes readonly aliases and stored bound methods.
  for (size_t i = 0; i < local_count; i++)
    if (locals[i].group == owner->group) locals[i].invalid = i == slot ? MOVED : LIVE_ALIAS;
  emit(IR_MOVE, owner->type, name.span)->index = slot;
  *source = NEW_RECORD;
  return as_expected(owner->type, expected, name.after);
}

static Span value_end(const Statement *node) {
  return node->moved.text ? node->moved.after : node->value->after;
}

static void declaration(const Statement *node) {
  Local local = binding(node->name);
  Type declared = node->type ? annotation(node->type) : EMPTY;
  local.type = transfer(node, declared, &local.group);
  if (local.group == NEW_RECORD) {
    Ownership group = { .loop = loop_depth };
    APPEND(groups, group_count, group_capacity, group);
    local.group = group_count - 1;
  }
  if (declared && local.type != declared) fail_at(value_end(node), "C241", "Wrong initializer type");
  emit(IR_SET, local.type, node->name.span)->index = add_local(local);
}

static void output(const Statement *node) {
  Name target = node->name, method = node->path[0];
  // A local struct hides the imported stream.
  size_t slot = find_local(target.text);
  if (slot < local_count && is_struct(locals[slot].type)) {
    member_index(locals[slot].type, method);
    fail_at(method.after, "C100", "Expected '='");
  }
  int log = console_enabled && same(target.text, "console");
  int err = error_enabled && same(target.text, "stderr");
  if (!log && !err && !(output_enabled && same(target.text, "stdout")))
    fail_at(target.span, "C207", "Unknown output target '%s'", target.text);
  const char *expected = log ? "log" : "write_line";
  if (!same(method.text, expected)) fail_at(method.span, "C102", "Expected '%s'", expected);
  Type type = expression(node->value);
  if (type >= FIRST_ENUM) fail_at(node->value->after, "C236", "Use if let to inspect an enum");
  if (!log && type != TEXT) fail_at(node->value->start, "C208", "write_line expects a string");
  emit(err ? IR_WRITE_ERROR : IR_WRITE, EMPTY, target.span);
}

static void assignment(const Statement *node) {
  size_t slot = find_local(node->name.text);
  if (slot == local_count || !is_struct(locals[slot].type))
    fail_at(node->name.span, "C207", "Unknown output target '%s'", node->name.text);
  require_live(&locals[slot], node->name.span);
  Type owner = locals[slot].type;
  emit(IR_GET, owner, node->name.span)->index = slot;
  for (size_t i = 0; i < node->path_count; i++) {
    Name name = node->path[i];
    if (!is_struct(owner)) fail_at(name.span, "C270", "Expected a struct before the field");
    unsigned index = member_index(owner, name);
    Definition *view = definition(owner);
    Variant *field = &view->members[index];
    if (i + 1 < node->path_count) {
      emit(IR_FIELD, field->payload, name.span)->index = index;
      owner = field->payload;
      continue;
    }
    if (view->tracking_receiver) active->writes[index] = 1;
    if (field->readonly || (view->frozen && view->frozen[index]))
      fail_at(name.span, "C271", "Cannot assign to readonly field '%s'", field->name);
    if (expected_expression(node->value, field->payload) != field->payload)
      fail_at(node->value->after, "C253", "Wrong type for field '%s'", field->name);
    emit(IR_SET_FIELD, EMPTY, name.span)->index = index;
  }
}

static Instruction *pattern_test(const Pattern *pattern, const Expr *subject, Local *value) {
  Name name = pattern->qualifier.text ? pattern->qualifier : pattern->variant;
  Type type = EMPTY;
  Kind kind = ENUM;
  unsigned tag;
  int bind;
  if (pattern->qualifier.text) {
    type = same(name.text, "IoError") ? IO_ERROR : named_type(name);
    if (!type) fail_at(name.span, "C215", "Expected an enum variant");
    if (is_struct(type)) fail_at(name.span, "C245", "Expected an enum");
    tag = member_index(type, pattern->variant);
    bind = payload_type(type, tag) != EMPTY;
  } else {
    int option = same(name.text, "Some") || same(name.text, "None");
    if (!option && !same(name.text, "Ok") && !same(name.text, "Err"))
      fail_at(name.span, "C215", "Expected an enum variant");
    kind = option ? OPTION : RESULT;
    tag = same(name.text, "None") || same(name.text, "Err");
    bind = !same(name.text, "None");
  }
  if (bind) {
    if (!pattern->binding.text) fail_at(pattern->open, "C100", "Expected '('");
    *value = binding(pattern->binding);
  } else if (pattern->binding.text) {
    fail_at(pattern->open, "C235", "This variant takes no value");
  }
  Type actual = expression(subject);
  if (kind != ENUM) {
    if (!has_kind(actual, kind))
      fail_at(subject->after, "C215", "Expected %s", kind == OPTION ? "Option" : "Result");
  } else if (actual != type) {
    fail_at(subject->after, "C237", "Pattern expects '%s'", definition(type)->name);
  }
  value->type = payload_type(actual, tag);
  Instruction *instruction = emit(IR_IF_VARIANT, value->type, pattern->start);
  instruction->number = tag;
  return instruction;
}

static int conditional(const Statement *node) {
  size_t saved = local_count;
  Instruction *instruction;
  if (node->pattern) {
    Local value = {0};
    instruction = pattern_test(node->pattern, node->value, &value);
    if (value.type) instruction->index = add_local(value);
  } else {
    if (expression(node->value) != BOOLEAN) fail_at(node->value->after, "C216", "Expected a bool condition");
    instruction = emit(IR_IF, EMPTY, node->start);
  }
  // Both branches start with the same permissions. Only paths reaching
  // the join can invalidate later reads or expose an alias.
  typedef struct { unsigned char invalid, escaped; } State;
  State *before = allocate(saved * sizeof(State));
  State *after_yes = allocate(saved * sizeof(State));
  for (size_t i = 0; i < saved; i++)
    before[i] = (State){ locals[i].invalid, groups[locals[i].group].escaped };
  Region *outer = enter(&instruction->body);
  int left = block(&node->body);
  for (size_t i = 0; i < saved; i++) {
    after_yes[i] = (State){ locals[i].invalid, groups[locals[i].group].escaped };
    locals[i].invalid = before[i].invalid;
  }
  for (size_t i = 0; i < saved; i++) groups[locals[i].group].escaped = before[i].escaped;
  local_count = saved;
  region = &instruction->otherwise;
  int right = block(&node->otherwise);
  region = outer;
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

static unsigned label_distance(const char *label) {
  for (unsigned distance = 0; distance < loop_depth; distance++) {
    const char *name = loops[loop_depth - distance - 1].name;
    if (name && same(name, label)) return distance;
  }
  return loop_depth;
}

static int repetition(const Statement *node) {
  if (loop_depth == MAX_BLOCKS) fail_at(node->start, "C106", "Block nesting limit exceeded");
  if (node->name.text && label_distance(node->name.text) != loop_depth)
    fail_at(node->name.span, "C226", "Duplicate loop label '%s'", node->name.text);
  struct Loop *loop = &loops[loop_depth];
  *loop = (struct Loop){ .name = node->name.text };
  size_t saved = local_count;
  Instruction *instruction;
  if (node->kind == STATEMENT_RANGE) {
    // A range evaluates both endpoints once. Its slot belongs to the body.
    Local index = binding(node->index);
    index.type = INTEGER;
    if (expression(node->value) != INTEGER)
      fail_at(node->value->after, "C223", "Expected an integer range start");
    if (expression(node->end) != INTEGER)
      fail_at(node->end->after, "C224", "Expected an integer range end");
    instruction = emit(IR_RANGE, EMPTY, node->start);
    instruction->flag = node->inclusive;
    instruction->index = add_local(index);
  } else {
    instruction = emit(IR_LOOP, EMPTY, node->start);
  }
  Region *outer = enter(&instruction->body);
  if (node->kind == STATEMENT_WHILE) {
    if (expression(node->value) != BOOLEAN) fail_at(node->value->after, "C216", "Expected a bool condition");
    emit(IR_TEST, EMPTY, node->value->start);
  }
  loop_depth++;
  int exits = block(&node->body);
  loop_depth--;
  region = outer;
  local_count = saved;
  int result = exits & RETURNED;
  if (node->kind != STATEMENT_LOOP || loop->has_break) result |= FALLTHROUGH;
  return result;
}

static int loop_exit(const Statement *node) {
  int stop = node->kind == STATEMENT_BREAK;
  if (!loop_depth) fail_at(node->start, "C225", "'%s' outside a loop", stop ? "break" : "continue");
  unsigned distance = 0;
  if (node->name.text) {
    distance = label_distance(node->name.text);
    if (distance == loop_depth) fail_at(node->name.span, "C227", "Unknown loop label '%s'", node->name.text);
  }
  if (stop) loops[loop_depth - distance - 1].has_break = 1;
  emit(stop ? IR_BREAK : IR_CONTINUE, EMPTY, node->start)->index = distance;
  return stop ? BROKEN : CONTINUED;
}

static int function_exit(const Statement *node) {
  int failure = node->kind == STATEMENT_FAIL;
  if (failure && (!active || !active->fallible))
    fail_at(node->start, "C242", "Use fail inside a function declared with '-> T ! E'");
  if (!active) fail_at(node->start, "C217", "Return outside a function");
  unsigned tag = failure ? FAILURE_TAG : SUCCESS_TAG;
  Type expected = active->fallible ? payload_type(active->result, tag) : active->result;
  unsigned source;
  Type actual = transfer(node, expected, &source);
  if (source != NEW_RECORD) active->fresh_result = 0;
  escape(source);
  if (actual != expected) {
    if (failure) fail_at(value_end(node), "C243", "Wrong failure type");
    fail_at(value_end(node), "C218", "Wrong return type");
  }
  if (active->fallible) construct(active->result, tag, node->start);
  emit(IR_RETURN, EMPTY, node->start);
  return RETURNED;
}

static int statement(const Statement *node) {
  switch (node->kind) {
    case STATEMENT_IF: return conditional(node);
    case STATEMENT_LOOP: case STATEMENT_WHILE: case STATEMENT_RANGE: return repetition(node);
    case STATEMENT_BREAK: case STATEMENT_CONTINUE: return loop_exit(node);
    case STATEMENT_RETURN: case STATEMENT_FAIL: return function_exit(node);
    case STATEMENT_LET: declaration(node); break;
    case STATEMENT_ASSIGN: assignment(node); break;
    case STATEMENT_OUTPUT: output(node); break;
  }
  return FALLTHROUGH;
}

static int block(const Block *node) {
  size_t saved = local_count;
  int exits = FALLTHROUGH;
  for (size_t i = 0; i < node->count; i++) {
    if (!(exits & FALLTHROUGH)) fail_at(node->statements[i]->start, "C214", "Unreachable statement");
    exits = (exits & ~FALLTHROUGH) | statement(node->statements[i]);
  }
  local_count = saved;
  return exits;
}

static void function_definition(const FunctionNode *node, Type owner) {
  Name name = node->name;
  if (find_function(owner, name.text, NULL)) fail_at(name.span, "C220", "Duplicate function '%s'", name.text);
  if (owner && find_member(owner, name.text) >= 0)
    fail_at(name.span, "C257", "Method '%s' conflicts with a field", name.text);
  Function *fn = active = allocate(sizeof *fn);
  *fn = (Function){ .name = name.text, .owner = owner, .restricted = node->is_private,
                    .receiver = owner && !node->is_static };
  unsigned fields = owner ? definition(owner)->count : 0;
  fn->writes = allocate(fields);
  fn->recursive_limits = allocate(fields);

  Local *outer_locals = locals;
  size_t outer_count = local_count, outer_capacity = local_capacity;
  locals = NULL;
  local_count = local_capacity = 0;

  int has_this = node->parameter_count && same(node->parameters[0].name.text, "this");
  if (fn->receiver && !has_this)
    fail_at(node->first, "C264", "Expected 'this' first in '%s' or declare 'static fn'", name.text);
  if (owner && node->is_static && has_this)
    fail_at(node->first, "C265", "A static function cannot receive 'this'");
  fn->parameters = allocate(node->parameter_count * sizeof(Type));
  for (size_t i = 0; i < node->parameter_count; i++) {
    const Parameter *parameter = &node->parameters[i];
    if (i == 255) fail_at(parameter->name.span, "C221", "Too many parameters");
    Local local;
    if (!i && fn->receiver) {
      local = (Local){ .name = "this" };
      // Preserve the origin of inferred aliases while checking the body.
      local.type = intern_view(owner, allocate(fields), 1);
    } else {
      local = binding(parameter->name);
      local.type = annotation(parameter->type);
    }
    fn->parameters[fn->count++] = local.type;
    add_local(local);
  }
  fn->result = annotation(node->result);
  fn->fresh_result = is_struct(fn->result);
  fn->fallible = node->error != NULL;
  if (fn->fallible) {
    fn->fresh_result = 0;
    Type error = annotation(node->error);
    fn->result = standard_enum(RESULT, fn->result, error, node->error->name.after);
  }
  APPEND(functions, function_count, function_capacity, fn);
  emit(IR_FUNCTION, EMPTY, name.span)->index = function_count - 1;
  Region *outer = enter(&fn->body);
  if (block(&node->body) & FALLTHROUGH) fail_at(node->after, "C222", "Missing return in '%s'", name.text);
  region = outer;
  if (fn->receiver) {
    for (unsigned i = 0; i < fields; i++)
      if (fn->writes[i] && fn->recursive_limits[i])
        fail_at(node->after, "C272", "Method '%s' requires write access to '%s'", name.text,
                definition(owner)->members[i].name);
  }
  active = NULL;
  locals = outer_locals;
  local_count = outer_count;
  local_capacity = outer_capacity;
}

static void import_names(const Item *item) {
  for (size_t i = 0; i < item->name_count; i++) {
    Name name = item->names[i];
    int *enabled = NULL;
    if (same(name.text, "stdin")) enabled = &input_enabled;
    if (same(name.text, "stdout")) enabled = &output_enabled;
    if (same(name.text, "stderr")) enabled = &error_enabled;
    if (same(name.text, "console")) enabled = &console_enabled;
    if (!enabled) fail_at(name.span, "C201", "Unknown import '%s'", name.text);
    if (*enabled) fail_at(name.span, "C202", "Duplicate import '%s'", name.text);
    const char *path = enabled == &console_enabled ? "std/console" : "std/io";
    if (!same(item->name.text, path)) fail_at(name.span, "C203", "'%s' belongs to '%s'", name.text, path);
    *enabled = 1;
  }
}

static void export_types(Module *module) {
  static const ModuleKind kinds[] = {
    [ENUM] = MODULE_ENUM, [OPTION] = MODULE_OPTION, [RESULT] = MODULE_RESULT,
    [RECORD] = MODULE_STRUCT, [METHOD] = MODULE_METHOD,
  };
  module->type_count = type_count;
  module->types = allocate(type_count * sizeof *module->types);
  for (size_t i = 0; i < type_count; i++) {
    Definition *source = types[i];
    ModuleType *target = &module->types[i];
    *target = (ModuleType){ .kind = source->base ? MODULE_VIEW : kinds[source->kind], .count = source->count,
                            .function = source->method, .bound = source->bound };
    target->members = allocate(source->count * sizeof *target->members);
    for (unsigned j = 0; j < source->count; j++) target->members[j] = layout(source->members[j].payload);
  }
}

static void export_functions(Module *module) {
  module->function_count = function_count;
  module->functions = allocate(function_count * sizeof *module->functions);
  for (size_t i = 0; i < function_count; i++) {
    Function *source = functions[i];
    ModuleFunction *target = &module->functions[i];
    *target = (ModuleFunction){ .name = source->name, .parameter_count = source->count,
                                .result = layout(source->result), .body = source->body };
    target->parameters = allocate(source->count * sizeof *target->parameters);
    for (size_t j = 0; j < source->count; j++) target->parameters[j] = layout(source->parameters[j]);
  }
}

Module *check(const Script *script) {
  Module *module = allocate(sizeof *module);
  types = NULL;
  functions = NULL;
  locals = NULL;
  groups = NULL;
  type_count = type_capacity = function_count = function_capacity = 0;
  local_count = local_capacity = group_count = group_capacity = 0;
  loop_depth = origin = 0;
  move_floor = 0;
  expected_type = EMPTY;
  active = NULL;
  input_enabled = output_enabled = error_enabled = console_enabled = 0;
  region = &module->main;
  Ownership unknown = {0};
  APPEND(groups, group_count, group_capacity, unknown);
  standard_types();
  uses_types = 0;
  Type owner = EMPTY;
  int reachable = 1;
  for (size_t i = 0; i < script->count; i++) {
    const Item *item = &script->items[i];
    if (!reachable) fail_at(item->start, "C214", "Unreachable statement");
    switch (item->kind) {
      case ITEM_IMPORT: import_names(item); break;
      case ITEM_TYPE: type_definition(item); break;
      case ITEM_FUNCTION:
        function_definition(item->function, item->function->owner.text ? owner : EMPTY);
        break;
      case ITEM_IMPL:
        owner = named_type(item->name);
        if (!is_struct(owner)) fail_at(item->name.span, "C258", "Expected a named struct after 'impl'");
        break;
      case ITEM_STATEMENT: reachable = statement(item->statement) & FALLTHROUGH; break;
    }
  }
  export_types(module);
  export_functions(module);
  module->uses_types = uses_types || type_count > STANDARD_TYPES;
  return module;
}
