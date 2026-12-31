#include "internal.h"
#include "bytecode/number.h"
#include "bytecode/text.h"
#include "bytecode/list.h"
#include "bytecode/native.h"
#include "lexer.h"
#include <float.h>
#include <limits.h>
#include <string.h>

typedef struct {
  unsigned *items;
  size_t count, capacity;
} List;

typedef struct Variable Variable;

typedef struct Interface Interface;

// An interface with its type arguments.
typedef struct {
  Interface *interface;
  Type *arguments;
} Bound;

typedef struct {
  Bound *items;
  size_t count, capacity;
} Bounds;

// Names of type parameters, what each one stands for and the interfaces it
// has to implement.
typedef struct {
  const char **names;
  Type *types;
  Bounds *bounds;
  unsigned count;
} Scope;

typedef struct Function Function;

struct Function {
  const char *name;
  const FunctionNode *node;
  // A generic function is checked once with unknown types. Each use with
  // other types makes a version of it, which has the generic one as origin.
  Function *origin;
  Scope scope;
  int abstract;  // Some type is still unknown.
  unsigned module;
  size_t position;  // Item index, which decides the globals it can see.
  Type result, owner;
  const Item *impl;  // The impl that declares it.
  Type references[2];  // Unbound and bound method reference types.
  // Indexed by field of the owner.
  unsigned char *writes;
  int fresh_result, receiver, restricted, fallible;
  Type *parameters;
  size_t count;
  Region body;
  // Functions can call later ones, so their effects are combined after
  // checking every body.
  List calls, receiver_calls, fresh_calls;
  int uses_shared, stores_reference;
  const Variable *needs;  // Last global that must exist before a call.
};

typedef struct {
  const char *name;
  // Several values, or a value that would nest without end, are stored
  // in a record. Then payload is that record and parts has their types.
  Type payload;
  Type *parts;
  unsigned part_count;
  int boxed;
  int restricted, readonly;
} Variant;

typedef enum { ENUM, OPTION, RESULT, RECORD, METHOD, LIST, ARRAY, PARAMETER } Kind;

typedef struct Generic Generic;

// Anonymous records, lists and method references have an empty name. The only
// member of a list or an array is its element.
typedef struct {
  const char *name;
  unsigned module;
  Kind kind;
  Variant *members;
  unsigned count;
  unsigned length;  // Of an array.
  unsigned depth;  // Tags needed by a value, or zero while unknown.
  int visiting;
  uint32_t shape_hash;
  // A view of base adds permissions but keeps its record layout.
  Type base;
  int tracking_receiver;
  unsigned char *frozen;
  unsigned method;
  int bound;
  // A version of a generic type with its arguments.
  Generic *generic;
  Type *arguments;
  int abstract;      // Contains a type parameter.
  unsigned nesting;  // Types inside types.
} Definition;

// A name of another module, already resolved to its declaration.
typedef struct {
  const char *local, *name;
  unsigned module;
} Import;

// A struct, enum or alias with type parameters.
struct Generic {
  const Item *item;
  unsigned module;
  Scope scope;  // Each name stands for an unknown type.
  Type self;    // The version with unknown types. An alias has none.
  int resolving;
};

// Its scope starts with Self, an unknown type that implements the interface.
// Then a default method is a generic function, and each type that inherits it
// uses a version of it.
struct Interface {
  const Item *item;
  unsigned module;
  Scope scope;
  Type self;
};

typedef struct {
  const Item *item;
  unsigned module;
  Type target;  // The version with unknown types if it is generic.
  Scope scope;
  Interface *interface;  // Absent in the impl of a type on its own.
  Type *arguments;
} Implementation;

typedef struct {
  Import *items;
  size_t count, capacity;
} Imports;

static const Tree *tree;
static unsigned module;  // Names are looked up from this one.
static Imports *imports;

static Definition **types;
static size_t type_count, type_capacity;
static Function **functions;
static size_t function_count, function_capacity;
static Function *active;
static Generic **generics;
static size_t generic_count, generic_capacity;
static Scope scope;  // Type parameters of the code being checked.
static unsigned instantiating;
static Interface **interfaces;
static size_t interface_count, interface_capacity;
static Implementation **implementations;
static size_t implementation_count, implementation_capacity;

// Bounds of the types written before every impl is known.
typedef struct {
  const Scope *wanted;
  const Type *arguments;
  unsigned first;
  Scope scope;
  Span span;
} BoundCheck;

static BoundCheck *bound_checks;
static size_t bound_check_count, bound_check_capacity;
static int impls_ready;

static struct Loop {
  const char *name;
  int has_break;
} loops[MAX_BLOCKS];
static unsigned loop_depth;
static unsigned loop_floor;  // A test cannot leave the loop over its cases.

static Test *tests;
static size_t test_count, test_capacity;
static unsigned test_depth;
static int testing;  // The code belongs to a test or to a describe.

struct Variable {
  const char *name;
  Global global;
  size_t order, position;
  unsigned module;
  int constant, exported;
};

typedef struct {
  const char *name;
  Type type;
  unsigned group;
  unsigned char invalid;
  const char *fixed;  // Why it cannot be reassigned.
  unsigned loop;
  unsigned module;
  Variable *variable;  // Set at the top level only.
} Local;

static Local *locals;
static size_t local_count, local_capacity;
static Variable **variables;
static size_t variable_count, variable_capacity;
static List globals;  // Indices of the variables used by functions.
static unsigned block_level;
static size_t item_position;

// A group tracks the identity of a fresh record across inferred aliases and
// bound methods. Group zero means its provenance is unknown. A group has no
// owner until a variable receives the record.
enum { MOVED = 1, LIVE_ALIAS = 2 };
typedef struct {
  unsigned loop;
  int escaped, owned;
  Function *producer;  // The record is fresh only if this function's result is.
  List loans;          // Functions that borrowed the record.
  Variable **holders;  // Top-level variables that held it.
  size_t holder_count, holder_capacity;
} Ownership;

typedef enum { NEEDS_FRESH, NEEDS_LOAN, NEEDS_HOLDERS, NEEDS_WRITE, NEEDS_GLOBALS } Requirement;

// Conditions that depend on functions checked later.
typedef struct {
  Requirement kind;
  Span span;
  const char *name;
  Function *function;
  unsigned index;  // Field, group or number of variables initialized.
} Deferred;

static Deferred *deferred;
static size_t deferred_count, deferred_capacity;

static Ownership *groups;
static size_t group_count, group_capacity;
static unsigned origin;
static size_t move_floor;

static int types_ready;
static Type expected_type;
static Region *region;

// A number written only with literals takes the type its context needs.
// It covers the instructions after "before".
typedef struct {
  int constant;
  Instruction *before, *last;
} Literal;

static Literal literal;
static Instruction **large_literals;  // They only fit in u64.
static size_t large_count, large_capacity;

static int same(const char *a, const char *b) {
  return !strcmp(a, b);
}

static const Import *find_import(const char *name) {
  if (module == BUILTIN) return NULL;
  const Imports *list = &imports[module];
  for (size_t i = 0; i < list->count; i++)
    if (same(name, list->items[i].local)) return &list->items[i];
  return NULL;
}

static void reject_imported(Name name) {
  if (find_import(name.text)) fail_at(name.span, "C202", "'%s' is already imported", name.text);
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

static int is_list(Type type) {
  return has_kind(type, LIST) || has_kind(type, ARRAY);
}

static int is_enum(Type type) {
  return type >= FIRST_ENUM && definition(type)->kind <= RESULT;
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
static int repetition(const Statement *node);
static int conditional(const Statement *node);
static Type adapt(Type type, const Literal *source, Type expected);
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

static void add(List *list, unsigned item) {
  APPEND(list->items, list->count, list->capacity, item);
}

static void defer(Requirement kind, Span span, const char *name, Function *function, unsigned index) {
  Deferred item = { kind, span, name, function, index };
  APPEND(deferred, deferred_count, deferred_capacity, item);
}

static void escape(unsigned group) {
  if (group) groups[group].escaped = 1;
}

static unsigned new_group(Function *producer) {
  Ownership group = { .producer = producer };
  APPEND(groups, group_count, group_capacity, group);
  return group_count - 1;
}

// The last declaration hides earlier ones with the same name.
static size_t find_local(const char *name) {
  const Import *import = active ? NULL : find_import(name);
  for (size_t i = local_count; i; i--) {
    const Local *local = &locals[i - 1];
    if (local->module == module ? same(name, local->name)
                                : import && local->module == import->module && local->variable &&
                                  local->variable->exported && same(import->name, local->name))
      return i - 1;
  }
  return local_count;
}

static Local binding(Name name) {
  if (same(name.text, "this"))
    fail_at(name.span, "C261", "'this' must be the first parameter of an impl function");
  return (Local){ .name = name.text };
}

static Local fixed_binding(Name name, const char *reason) {
  Local local = binding(name);
  local.fixed = reason;
  return local;
}

// A function sees the last declaration before it, or else the first after it.
static Variable *find_global(const char *name) {
  Variable *found = NULL;
  for (size_t i = 0; active && i < variable_count; i++) {
    Variable *variable = variables[i];
    if (variable->module != module || !same(name, variable->name)) continue;
    if (variable->position > active->position) return found ? found : variable;
    found = variable;
  }
  const Import *import = active && !found ? find_import(name) : NULL;
  for (size_t i = variable_count; import && i; i--) {
    Variable *variable = variables[i - 1];
    if (variable->module == import->module && variable->exported && same(import->name, variable->name)) return variable;
  }
  return found;
}

static void use_global(Variable *variable) {
  if (!variable->global.used) {
    variable->global.used = 1;
    variable->global.index = globals.count;
    add(&globals, variable->order);
  }
  if (!active->needs || active->needs->order < variable->order) active->needs = variable;
  if (variable->global.type >= FIRST_ENUM) active->uses_shared = 1;
}

static unsigned add_local(Local local) {
  local.loop = loop_depth;
  local.module = module;
  APPEND(locals, local_count, local_capacity, local);
  return local_count - 1;
}

static unsigned nesting(Type type) {
  return type < FIRST_ENUM ? 0 : definition(type)->nesting;
}

static int is_abstract(Type type) {
  return type >= FIRST_ENUM && definition(type)->abstract;
}

static Type register_type(Definition value) {
  value.module = module;
  // The members of other named types are not known yet.
  int composed = !*value.name || value.kind == OPTION || value.kind == RESULT;
  for (unsigned i = 0; composed && i < value.count; i++) {
    Type member = value.members[i].payload;
    value.abstract |= is_abstract(member);
    if (nesting(member) >= value.nesting) value.nesting = nesting(member) + 1;
  }
  if (value.kind == METHOD) value.abstract = functions[value.method]->abstract;
  Definition *copy = allocate(sizeof *copy);
  *copy = value;
  APPEND(types, type_count, type_capacity, copy);
  return FIRST_ENUM + type_count - 1;
}

static unsigned enum_depth(Type type);

static Type standard_enum(Kind kind, Type success, Type failure, Span span) {
  for (size_t i = 0; i < type_count; i++)
    if (types[i]->kind == kind && types[i]->members[SUCCESS_TAG].payload == success &&
        types[i]->members[FAILURE_TAG].payload == failure) return FIRST_ENUM + i;
  int option = kind == OPTION;
  Variant *members = allocate(2 * sizeof *members);
  members[SUCCESS_TAG] = (Variant){ .name = option ? "Some" : "Ok", .payload = success };
  members[FAILURE_TAG] = (Variant){ .name = option ? "None" : "Err", .payload = failure };
  Type type = register_type((Definition){ .name = option ? "Option" : "Result", .kind = kind,
                                          .members = members, .count = 2 });
  if (types_ready && !instantiating && !enum_depth(type)) fail_at(span, "C238", "Enum nesting limit exceeded");
  return type;
}

// A length of zero makes a list.
static Type list_type(Type element, unsigned length) {
  Kind kind = length ? ARRAY : LIST;
  for (size_t i = 0; i < type_count; i++)
    if (types[i]->kind == kind && types[i]->members[0].payload == element && types[i]->length == length)
      return FIRST_ENUM + i;
  Variant *members = allocate(sizeof *members);
  members[0] = (Variant){ .name = "", .payload = element };
  return register_type((Definition){ .name = "", .kind = kind, .members = members, .count = 1, .length = length });
}

static void standard_types(void) {
  Span none = {0};
  standard_enum(OPTION, TEXT, EMPTY, none);
  Variant *errors = allocate(6 * sizeof *errors);
  errors[0] = (Variant){ .name = "Read", .payload = TEXT };
  errors[1] = (Variant){ .name = "Write", .payload = TEXT };
  register_type((Definition){ .name = "IoError", .members = errors, .count = 2 });
  standard_enum(RESULT, LINE_OPTION, IO_ERROR, none);
  standard_enum(RESULT, VOID, IO_ERROR, none);
  errors[2] = (Variant){ .name = "OutOfRange", .payload = TEXT };
  register_type((Definition){ .name = "CastError", .members = errors + 2, .count = 1 });
  errors[3] = (Variant){ .name = "Invalid", .payload = TEXT };
  errors[4] = (Variant){ .name = "OutOfRange", .payload = TEXT };
  register_type((Definition){ .name = "ParseError", .members = errors + 3, .count = 2 });
  errors[5] = (Variant){ .name = "OutOfRange", .payload = TEXT };
  register_type((Definition){ .name = "IndexError", .members = errors + 5, .count = 1 });
}

typedef enum { PENDING, RESOLVING, RESOLVED } Progress;

typedef struct {
  Name name;
  const TypeNode *node;
  unsigned module;
  Type type;
  Progress progress;
} Alias;

static Alias *aliases;
static size_t alias_count, alias_capacity;

static Alias *find_alias(const char *name, unsigned home) {
  for (size_t i = 0; i < alias_count; i++)
    if (aliases[i].module == home && same(name, aliases[i].name.text)) return &aliases[i];
  return NULL;
}

static Type value_annotation(const TypeNode *node);

static Type resolve_alias(Alias *alias) {
  if (alias->progress == RESOLVING)
    fail_at(alias->name.span, "C287", "Type '%s' refers to itself", alias->name.text);
  if (alias->progress == PENDING) {
    alias->progress = RESOLVING;
    unsigned outer = module;
    module = alias->module;
    alias->type = value_annotation(alias->node);
    module = outer;
    alias->progress = RESOLVED;
  }
  return alias->type;
}

static Generic *find_generic(const char *name) {
  const Import *import = find_import(name);
  unsigned home = import ? import->module : module;
  if (import) name = import->name;
  for (size_t i = 0; i < generic_count; i++)
    if (generics[i]->module == home && same(generics[i]->item->name.text, name)) return generics[i];
  return NULL;
}

static Interface *find_interface(const char *name) {
  const Import *import = find_import(name);
  unsigned home = import ? import->module : module;
  if (import) name = import->name;
  for (size_t i = 0; i < interface_count; i++)
    if (interfaces[i]->module == home && same(interfaces[i]->item->name.text, name)) return interfaces[i];
  return NULL;
}

// Structs, enums and aliases. An alias can also name a primitive type.
static Type named_type(Name name) {
  for (unsigned i = 0; i < scope.count; i++)
    if (same(name.text, scope.names[i])) return scope.types[i];
  if (same(name.text, "Self")) {
    if (!active || !active->owner) fail_at(name.span, "C266", "'Self' requires an enclosing impl");
    return active->owner;
  }
  const Import *import = find_import(name.text);
  unsigned home = import ? import->module : module;
  const char *text = import ? import->name : name.text;
  for (size_t i = 0; i < type_count; i++)
    if (same(text, types[i]->name) && (types[i]->module == home || types[i]->module == BUILTIN) &&
        types[i]->kind != OPTION && types[i]->kind != RESULT && types[i]->kind != PARAMETER && !types[i]->generic)
      return FIRST_ENUM + i;
  Alias *alias = find_alias(text, home);
  return alias ? resolve_alias(alias) : EMPTY;
}

static int inside_impl(Type owner) {
  if (!active || !active->owner) return 0;
  if (owner < FIRST_ENUM || active->owner < FIRST_ENUM) return active->owner == owner;
  // An interface can bring its own impl for a type of another file.
  if (active->module != definition(owner)->module) return 0;
  const Generic *generic = definition(owner)->generic;
  return active->owner == layout(owner) || (generic && definition(active->owner)->generic == generic);
}

static int find_member(Type type, const char *name) {
  if (type < FIRST_ENUM) return -1;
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
  for (size_t i = 0; i < type_count; i++)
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
  for (size_t i = 0; i < type_count; i++) {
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

static int is_tuple(Type type) {
  return is_struct(type) && !*definition(type)->name && same(definition(type)->members[0].name, "000");
}

static Type tuple_type(const Type *parts, unsigned count);
static Type annotation(const TypeNode *node);

static Type value_annotation(const TypeNode *node) {
  Type type = annotation(node);
  if (type == VOID) fail_at(node->name.span, "C292", "void has no value to store");
  return type;
}

static Type instantiate_type(Generic *generic, const Type *arguments, Span span);

static void require_bounds(const Scope *wanted, const Type *arguments, unsigned first, Span span);

static Type applied_type(Generic *generic, const TypeNode *node) {
  unsigned count = generic->scope.count;
  if (node->parameter_count != count)
    fail_at(node->name.span, "C315", "'%s' needs %u type argument%s, as in %s<int%s>", node->name.text, count,
            count == 1 ? "" : "s", node->name.text, count == 1 ? "" : ", ...");
  Type *arguments = allocate(count * sizeof *arguments);
  for (unsigned i = 0; i < count; i++) arguments[i] = value_annotation(node->parameters[i]);
  require_bounds(&generic->scope, arguments, 0, node->name.span);
  return instantiate_type(generic, arguments, node->name.span);
}

static Type annotation(const TypeNode *node) {
  Name name = node->name;
  if (node->kind == TYPE_SHAPE) {
    Variant *fields = allocate(node->member_count * sizeof *fields);
    unsigned *order = allocate(node->member_count * sizeof *order);
    for (unsigned i = 0; i < node->member_count; i++) {
      insert_field(fields, order, i, node->members[i].name);
      Type type = value_annotation(node->members[i].type);
      fields[order[i]].payload = type;
    }
    return intern_shape(fields, node->member_count);
  }
  if (node->kind == TYPE_LIST) return list_type(value_annotation(node->arguments[0]), node->length);
  if (node->kind == TYPE_TUPLE) {
    if (node->member_count > MAX_MEMBERS) fail_at(name.span, "C230", "Too many values");
    Type *parts = allocate(node->member_count * sizeof *parts);
    for (size_t i = 0; i < node->member_count; i++) parts[i] = value_annotation(node->members[i].type);
    return tuple_type(parts, node->member_count);
  }
  if (node->kind == TYPE_FAMILY) {
    Type success = annotation(node->arguments[0]);
    Type failure = node->arguments[1] ? annotation(node->arguments[1]) : EMPTY;
    return standard_enum(node->arguments[1] ? RESULT : OPTION, success, failure, name.after);
  }
  int primitive = number_type(name.text) || same(name.text, "string") || same(name.text, "bool") || same(name.text, "void");
  if (primitive && node->parameter_count) fail_at(name.span, "C315", "'%s' has no type parameters", name.text);
  if (number_type(name.text)) return number_type(name.text);
  if (same(name.text, "string")) return TEXT;
  if (same(name.text, "bool")) return BOOLEAN;
  if (same(name.text, "void")) return VOID;
  int parameter = 0;
  for (unsigned i = 0; i < scope.count; i++) parameter |= same(name.text, scope.names[i]);
  Generic *generic = parameter ? NULL : find_generic(name.text);
  Type type = generic ? applied_type(generic, node) : named_type(name);
  if (!type && find_interface(name.text))
    fail_at(name.span, "C325", "'%s' is an interface. Use it to limit a type parameter, as in <T: %s>", name.text, name.text);
  if (!type) fail_at(name.span, "C213", "Expected a type");
  if (!generic && node->parameter_count) fail_at(name.span, "C315", "'%s' has no type parameters", name.text);
  if (!node->frozen_count) return type;
  if (!is_struct(type)) fail_at(name.after, "C270", "Expected a struct before readonly fields");
  // An alias can already protect some fields.
  const unsigned char *protected = definition(type)->frozen;
  unsigned char *frozen = allocate(definition(type)->count);
  for (size_t i = 0; i < node->frozen_count; i++) {
    Name field = node->frozen[i];
    unsigned index = member_index(type, field);
    if (frozen[index]) fail_at(field.after, "C274", "Repeated readonly field '%s'", field.text);
    frozen[index] = 1;
  }
  for (unsigned i = 0; protected && i < definition(type)->count; i++) frozen[i] |= protected[i];
  return intern_view(layout(type), frozen, 0);
}

static int is_reserved(Name name) {
  static const char *const reserved[] = { "bool", "string", "void", "Option", "Result", "Self" };
  for (size_t i = 0; i < sizeof reserved / sizeof *reserved; i++)
    if (same(name.text, reserved[i])) return 1;
  return number_type(name.text) != EMPTY;
}

static Type opaque_type(const char *name) {
  return register_type((Definition){ .name = name, .kind = PARAMETER, .abstract = 1 });
}

// Joins the parameters of an impl with the ones of its function.
static Scope declare_parameters(Scope outer, const TypeParameter *parameters, size_t count) {
  if (!count) return outer;
  Scope result = { allocate((outer.count + count) * sizeof *result.names),
                   allocate((outer.count + count) * sizeof *result.types),
                   allocate((outer.count + count) * sizeof *result.bounds), outer.count };
  for (unsigned i = 0; i < outer.count; i++) {
    result.names[i] = outer.names[i];
    result.types[i] = outer.types[i];
    result.bounds[i] = outer.bounds[i];
  }
  for (size_t i = 0; i < count; i++) {
    Name name = parameters[i].name;
    if (is_reserved(name)) fail_at(name.span, "C317", "'%s' already names a type", name.text);
    for (unsigned j = 0; j < result.count; j++)
      if (same(name.text, result.names[j])) fail_at(name.span, "C317", "Duplicate type parameter '%s'", name.text);
    result.names[result.count] = name.text;
    result.types[result.count++] = opaque_type(name.text);
  }
  return result;
}

static Bound applied_interface(const TypeNode *node) {
  Name name = node->name;
  Interface *interface = find_interface(name.text);
  if (!interface) fail_at(name.span, "C325", "'%s' is not an interface", name.text);
  unsigned count = interface->scope.count - 1;
  if (node->parameter_count != count) {
    if (!count) fail_at(name.span, "C315", "'%s' has no type parameters", name.text);
    fail_at(name.span, "C315", "'%s' needs %u type argument%s, as in %s<int%s>", name.text, count,
            count == 1 ? "" : "s", name.text, count == 1 ? "" : ", ...");
  }
  Bound bound = { interface, allocate(count * sizeof(Type)) };
  for (unsigned i = 0; i < count; i++) bound.arguments[i] = value_annotation(node->parameters[i]);
  return bound;
}

// The limits can mention any parameter, so read them after all the names.
static void resolve_bounds(Scope *target, const TypeParameter *parameters, size_t count) {
  Scope outer = scope;
  scope = *target;
  for (size_t i = 0; i < count; i++) {
    Bounds *bounds = &target->bounds[target->count - count + i];
    for (size_t j = 0; j < parameters[i].bound_count; j++) {
      Bound bound = applied_interface(parameters[i].bounds[j]);
      APPEND(bounds->items, bounds->count, bounds->capacity, bound);
    }
  }
  scope = outer;
}

static void reserve_name(Name name) {
  int duplicate = is_reserved(name);
  for (size_t i = 0; i < type_count; i++)
    duplicate |= (types[i]->module == module || types[i]->module == BUILTIN) && !types[i]->generic &&
                 types[i]->kind != PARAMETER && same(name.text, types[i]->name);
  reject_imported(name);
  if (duplicate || find_generic(name.text) || find_interface(name.text) || find_alias(name.text, module)) fail_at(name.span, "C229", "Duplicate type '%s'", name.text);
}

static Definition declare_members(const Item *item) {
  Definition type = { .name = item->name.text, .kind = item->record ? RECORD : ENUM };
  type.members = allocate(item->member_count * sizeof(Variant));
  for (size_t i = 0; i < item->member_count; i++) {
    const Member *member = &item->members[i];
    if (type.count == MAX_MEMBERS) fail_at(member->name.span, "C230", "Too many variants");
    for (unsigned j = 0; j < type.count; j++)
      if (same(member->name.text, type.members[j].name))
        fail_at(member->name.span, item->record ? "C252" : "C231", "Duplicate %s '%s'",
                item->record ? "field" : "variant", member->name.text);
    type.members[type.count++] = (Variant){ .name = member->name.text, .restricted = member->is_private,
                                            .readonly = member->readonly };
  }
  return type;
}

static void declare_type(const Item *item) {
  Name name = item->name;
  reserve_name(name);
  if (item->kind == ITEM_INTERFACE) {
    Interface *interface = allocate(sizeof *interface);
    *interface = (Interface){ .item = item, .module = module, .self = opaque_type("Self") };
    Scope self = { allocate(sizeof(char *)), allocate(sizeof(Type)), allocate(sizeof(Bounds)), 1 };
    self.names[0] = "Self";
    self.types[0] = interface->self;
    interface->scope = declare_parameters(self, item->generics, item->generic_count);
    Bound bound = { interface, interface->scope.types + 1 };
    APPEND(interface->scope.bounds[0].items, interface->scope.bounds[0].count, interface->scope.bounds[0].capacity, bound);
    APPEND(interfaces, interface_count, interface_capacity, interface);
    return;
  }
  if (item->generic_count) {
    Generic *generic = allocate(sizeof *generic);
    *generic = (Generic){ .item = item, .module = module };
    generic->scope = declare_parameters((Scope){0}, item->generics, item->generic_count);
    if (item->kind == ITEM_TYPE) {
      Definition type = declare_members(item);
      type.generic = generic;
      type.arguments = generic->scope.types;
      type.abstract = type.nesting = 1;
      generic->self = register_type(type);
    }
    APPEND(generics, generic_count, generic_capacity, generic);
    return;
  }
  if (item->kind == ITEM_ALIAS) {
    Alias alias = { .name = name, .node = item->type, .module = module };
    APPEND(aliases, alias_count, alias_capacity, alias);
    return;
  }
  register_type(declare_members(item));
}

static Type tuple_type(const Type *parts, unsigned count) {
  // Digits cannot clash with the field names of a program.
  Variant *fields = allocate(count * sizeof *fields);
  for (unsigned i = 0; i < count; i++) {
    char *name = allocate(12);
    snprintf(name, 12, "%03u", i);
    fields[i] = (Variant){ .name = name, .payload = parts[i] };
  }
  return intern_shape(fields, count);
}

static void define_type(const Item *item, Type self) {
  Definition *type = definition(self);
  for (size_t i = 0; i < item->member_count; i++) {
    const Member *member = &item->members[i];
    Variant *variant = &type->members[i];
    if (item->record) {
      variant->payload = value_annotation(member->type);
      continue;
    }
    unsigned count = member->payload_count;
    if (count > MAX_MEMBERS) fail_at(member->name.span, "C230", "Too many values");
    variant->parts = allocate(count * sizeof(Type));
    variant->part_count = count;
    for (unsigned j = 0; j < count; j++) variant->parts[j] = value_annotation(member->payload[j]);
    variant->boxed = count > 1;
    if (count) variant->payload = count > 1 ? tuple_type(variant->parts, count) : variant->parts[0];
  }
}

// Every enum inside an enum needs a tag. A record starts again from zero, so
// box the values of an enum that contains itself or nests too far.
// Returns zero when a standard enum cannot be represented on its own.
static unsigned enum_depth(Type type) {
  Definition *owner = definition(type);
  if (owner->depth) return owner->depth;
  if (owner->visiting) return 0;
  owner->visiting = 1;
  unsigned depth = 1;
  for (unsigned i = 0; i < owner->count; i++) {
    Variant *variant = &owner->members[i];
    if (variant->payload < FIRST_ENUM || definition(variant->payload)->kind > RESULT) continue;
    unsigned inner = enum_depth(variant->payload);
    if (!inner || inner == MAX_TAGS) {
      if (owner->kind != ENUM) {
        owner->visiting = 0;
        return 0;
      }
      variant->boxed = 1;
      variant->payload = tuple_type(variant->parts, 1);
    } else if (inner >= depth) {
      depth = inner + 1;
    }
  }
  owner->visiting = 0;
  return owner->depth = depth;
}

enum { MAX_NESTING = 32 };

static void check_nesting(const char *name, const Type *arguments, unsigned count, Span span) {
  for (unsigned i = 0; i < count; i++)
    if (nesting(arguments[i]) > MAX_NESTING) fail_at(span, "C319", "'%s' needs endless versions of itself", name);
}

static Type instantiate_alias(Generic *generic) {
  if (generic->resolving) fail_at(generic->item->name.span, "C287", "Type '%s' refers to itself", generic->item->name.text);
  generic->resolving = 1;
  Type type = value_annotation(generic->item->type);
  generic->resolving = 0;
  return type;
}

static Type instantiate_type(Generic *generic, const Type *arguments, Span span) {
  const Item *item = generic->item;
  unsigned count = generic->scope.count;
  size_t size = count * sizeof *arguments;
  for (size_t i = 0; i < type_count; i++)
    if (types[i]->generic == generic && !types[i]->base && !memcmp(types[i]->arguments, arguments, size))
      return FIRST_ENUM + i;
  check_nesting(item->name.text, arguments, count, span);
  Scope outer = scope;
  unsigned outer_module = module;
  size_t first = type_count;
  int version = arguments != generic->scope.types;
  scope = generic->scope;
  scope.types = memcpy(allocate(size), arguments, size);
  module = generic->module;
  // The checks on the type itself already cover its versions.
  instantiating += version;
  Type type;
  if (item->kind == ITEM_ALIAS) {
    type = instantiate_alias(generic);
  } else {
    Definition value = declare_members(item);
    value.generic = generic;
    value.arguments = scope.types;
    for (unsigned i = 0; i < count; i++) {
      value.abstract |= is_abstract(arguments[i]);
      if (nesting(arguments[i]) >= value.nesting) value.nesting = nesting(arguments[i]) + 1;
    }
    type = register_type(value);
    define_type(item, type);
  }
  instantiating -= version;
  scope = outer;
  module = outer_module;
  // Tags depend on every member, so count them after the outermost type.
  for (int step = 0; types_ready && !instantiating && step < 2; step++)
    for (size_t i = first; i < type_count; i++) {
      Kind kind = types[i]->kind;
      if (step ? (kind == OPTION || kind == RESULT) && !enum_depth(FIRST_ENUM + i) : kind == ENUM && !enum_depth(FIRST_ENUM + i))
        fail_at(span, "C238", "Enum nesting limit exceeded");
    }
  return type;
}

// The version with unknown types of a generic one.
static Type declared_type(const Item *item) {
  return item->generic_count ? find_generic(item->name.text)->self : named_type(item->name);
}

// A type needs at least one finite value. Repeat until nothing changes.
static void check_finite_types(void) {
  size_t count = type_count;
  unsigned char *finite = allocate(count);
  int changed = 1;
  while (changed) {
    changed = 0;
    for (size_t i = 0; i < count; i++) {
      Definition *type = types[i];
      if (finite[i]) continue;
      int all = 1, any = 0;
      for (unsigned j = 0; j < type->count; j++) {
        Type member = type->members[j].payload;
        int known = member < FIRST_ENUM || finite[layout(member) - FIRST_ENUM];
        all &= known;
        any |= known;
      }
      finite[i] = type->kind == LIST || type->kind == PARAMETER || (type->kind == RECORD || type->kind == ARRAY ? all : any);
      changed |= finite[i];
    }
  }
  for (module = 0; module < tree->count; module++) {
    const Script *script = tree->scripts[module];
    for (size_t i = 0; i < script->count; i++) {
      const Item *item = &script->items[i];
      if (item->kind == ITEM_TYPE && !finite[declared_type(item) - FIRST_ENUM])
        fail_at(item->name.span, "C287", "Type '%s' always contains another '%s'. Use Option to end it",
                item->name.text, item->name.text);
    }
  }
}

static void define_types(void) {
  for (module = 0; module < tree->count; module++) {
    const Script *script = tree->scripts[module];
    for (size_t i = 0; i < script->count; i++)
      if (script->items[i].kind == ITEM_TYPE || script->items[i].kind == ITEM_ALIAS ||
          script->items[i].kind == ITEM_INTERFACE) declare_type(&script->items[i]);
  }
  for (size_t i = 0; i < generic_count; i++) {
    module = generics[i]->module;
    resolve_bounds(&generics[i]->scope, generics[i]->item->generics, generics[i]->item->generic_count);
  }
  for (size_t i = 0; i < interface_count; i++) {
    module = interfaces[i]->module;
    resolve_bounds(&interfaces[i]->scope, interfaces[i]->item->generics, interfaces[i]->item->generic_count);
  }
  for (size_t i = 0; i < alias_count; i++) resolve_alias(&aliases[i]);
  for (size_t i = 0; i < generic_count; i++)
    if (generics[i]->item->kind == ITEM_ALIAS)
      instantiate_type(generics[i], generics[i]->scope.types, generics[i]->item->name.span);
  for (module = 0; module < tree->count; module++) {
    const Script *script = tree->scripts[module];
    for (size_t i = 0; i < script->count; i++)
      if (script->items[i].kind == ITEM_TYPE) {
        const Item *item = &script->items[i];
        if (item->generic_count) scope = find_generic(item->name.text)->scope;
        define_type(item, declared_type(item));
        scope = (Scope){0};
      }
  }
  for (size_t i = 0; i < type_count; i++)
    if (types[i]->kind == ENUM) enum_depth(FIRST_ENUM + i);
  for (size_t i = 0; i < type_count; i++)
    if ((types[i]->kind == OPTION || types[i]->kind == RESULT) && !enum_depth(FIRST_ENUM + i))
      fail("C238", "Enum nesting limit exceeded");
  types_ready = 1;
  check_finite_types();
}

// Methods belong to their type and can be used from any module.
static Function *find_function(Type owner, const char *name, unsigned *index) {
  const Import *import = owner ? NULL : find_import(name);
  unsigned home = import ? import->module : module;
  if (import) name = import->name;
  for (size_t i = 0; i < function_count; i++)
    if (functions[i]->owner == owner && functions[i]->origin == functions[i] &&
        (owner || functions[i]->module == home) && same(name, functions[i]->name)) {
      if (index) *index = i;
      return functions[i];
    }
  return NULL;
}

static unsigned instantiate_function(Function *origin, const Type *arguments, Span span);

// A method with the type arguments known from its receiver. If it has more
// parameters of its own, they are inferred at the call.
typedef struct {
  Function *function;
  unsigned index;
  const Type *known;
  unsigned count;
} Method;

static Type replace(const Scope *parameters, const Type *arguments, Type type, Span span);
static const Type *find_implementation(Type type, const Interface *interface, int limited);

static const Type *with_self(Type owner, const Type *arguments, unsigned count) {
  Type *result = allocate((count + 1) * sizeof *result);
  result[0] = owner;
  for (unsigned i = 0; i < count; i++) result[i + 1] = arguments[i];
  return result;
}

static const Bounds *parameter_bounds(Type type) {
  for (unsigned i = 0; i < scope.count; i++)
    if (scope.types[i] == type) return &scope.bounds[i];
  return NULL;
}

static Method find_method(Type owner, const char *name) {
  Method result = {0};
  if (has_kind(owner, PARAMETER)) {
    const Bounds *bounds = parameter_bounds(owner);
    for (size_t i = 0; bounds && i < bounds->count; i++) {
      const Interface *interface = bounds->items[i].interface;
      result.function = find_function(interface->self, name, &result.index);
      if (!result.function) continue;
      result.count = interface->scope.count;
      result.known = with_self(owner, bounds->items[i].arguments, result.count - 1);
      return result;
    }
    return result;
  }
  const Generic *generic = owner < FIRST_ENUM ? NULL : definition(owner)->generic;
  result.function = find_function(generic ? generic->self : owner, name, &result.index);
  if (result.function) {
    result.count = generic ? generic->scope.count : 0;
    result.known = generic ? definition(owner)->arguments : NULL;
    return result;
  }
  // The type can inherit the method from an interface.
  for (size_t i = 0; i < interface_count; i++) {
    const Interface *interface = interfaces[i];
    Function *function = find_function(interface->self, name, &result.index);
    const Type *arguments = function ? find_implementation(owner, interface, 0) : NULL;
    if (!arguments) continue;
    result.function = function;
    result.count = interface->scope.count;
    result.known = with_self(owner, arguments, result.count - 1);
    return result;
  }
  return result;
}

// Writes through this and its aliases are part of the method's contract.
// Check it when capturing the method as well as when calling it directly.
static void check_receiver(Type type, unsigned index, Span span) {
  if (type < FIRST_ENUM) return;
  Definition *view = definition(type);
  Function *method = functions[index];
  for (unsigned i = 0; view->frozen && i < view->count; i++)
    if (view->frozen[i]) defer(NEEDS_WRITE, span, method->name, method, i);
  if (view->tracking_receiver) add(&active->receiver_calls, index);
}

// Record every function that main or a body can reach from here.
static void use_function(unsigned index, Span span) {
  if (active) add(&active->calls, index);
  else defer(NEEDS_GLOBALS, span, functions[index]->name, functions[index], variable_count);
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
  result = adapt(result, &literal, expected);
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

static void declare_function(const FunctionNode *node, Type owner, size_t position, Scope parameters, Function *origin);

static const Expr *upcoming(const Chain *chain, ExprKind kind) {
  if (chain->next == chain->count || chain->nodes[chain->next]->kind != kind) return NULL;
  return chain->nodes[chain->next];
}

// The type that the context expects, if the chain ends here.
static Type final_type(const Chain *chain) {
  return chain->next == chain->count ? expected_type : EMPTY;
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

static void lend(unsigned group, int borrows, unsigned function) {
  if (!borrows) escape(group);
  else if (group) add(&groups[group].loans, function);
}

// Finds the type arguments of a call or a literal from its values.
typedef struct {
  const Scope *scope;
  Type *types;
  // A type from the context or from a literal number gives way to others.
  unsigned char *weak;
} Inference;

static Inference start_inference(const Scope *parameters) {
  return (Inference){ parameters, allocate(parameters->count * sizeof(Type)), allocate(parameters->count) };
}

static int parameter_index(const Inference *in, Type type) {
  for (unsigned i = 0; i < in->scope->count; i++)
    if (in->scope->types[i] == type) return i;
  return -1;
}

static int same_shape(const Definition *a, const Definition *b) {
  if (*a->name || *b->name || a->count != b->count) return 0;
  for (unsigned i = 0; i < a->count; i++)
    if (!same(a->members[i].name, b->members[i].name)) return 0;
  return 1;
}

static void infer(Inference *in, Type pattern, Type actual, int weak) {
  if (!is_abstract(pattern) || !actual || actual == VOID) return;
  int index = parameter_index(in, pattern);
  if (index >= 0) {
    Type *known = &in->types[index];
    if (*known == actual) in->weak[index] &= weak;
    if (*known && (!in->weak[index] || (weak && !(is_float(actual) && is_integer(*known))))) return;
    *known = actual;
    in->weak[index] = weak;
    return;
  }
  if (actual < FIRST_ENUM) return;
  const Definition *a = definition(layout(pattern)), *b = definition(layout(actual));
  if (a->kind != b->kind) return;
  if (a->generic) {
    for (unsigned i = 0; a->generic == b->generic && i < a->generic->scope.count; i++)
      infer(in, a->arguments[i], b->arguments[i], weak);
    return;
  }
  if (a->kind == ENUM || a->kind == METHOD || a->kind == PARAMETER || (a->kind == RECORD && !same_shape(a, b))) return;
  for (unsigned i = 0; i < a->count; i++) infer(in, a->members[i].payload, b->members[i].payload, weak);
}

// Replaces the parameters. Returns EMPTY while any of them is unknown.
static Type substitute(const Inference *in, Type type, Span span) {
  if (!is_abstract(type)) return type;
  int index = parameter_index(in, type);
  if (index >= 0) return in->types[index];
  const Definition *source = definition(type);
  if (source->base) {
    Type base = substitute(in, source->base, span);
    return base ? intern_view(base, source->frozen, source->tracking_receiver) : EMPTY;
  }
  if (source->generic) {
    unsigned count = source->generic->scope.count;
    Type *arguments = allocate(count * sizeof *arguments);
    for (unsigned i = 0; i < count; i++)
      if (!(arguments[i] = substitute(in, source->arguments[i], span))) return EMPTY;
    return instantiate_type(source->generic, arguments, span);
  }
  if (source->kind == METHOD || source->kind == PARAMETER) return type;
  Variant *members = allocate(source->count * sizeof *members);
  for (unsigned i = 0; i < source->count; i++) {
    members[i] = source->members[i];
    members[i].payload = substitute(in, source->members[i].payload, span);
    if (!members[i].payload && source->members[i].payload) return EMPTY;
  }
  if (source->kind == LIST || source->kind == ARRAY) return list_type(members[0].payload, source->length);
  if (source->kind == RECORD) return intern_shape(members, source->count);
  return standard_enum(source->kind, members[SUCCESS_TAG].payload, members[FAILURE_TAG].payload, span);
}

static Type replace(const Scope *parameters, const Type *arguments, Type type, Span span) {
  Inference in = { .scope = parameters, .types = (Type *)arguments };
  return substitute(&in, type, span);
}

static const char *type_text(Type type);

static const char *join_types(const char *name, const Type *arguments, unsigned count, const char *open, const char *close) {
  char *text = allocate(160);
  size_t used = snprintf(text, 160, "%s%s", name, count ? open : "");
  for (unsigned i = 0; i < count && used < 150; i++)
    used += snprintf(text + used, 160 - used, "%s%s", i ? ", " : "", type_text(arguments[i]));
  if (count && used < 150) snprintf(text + used, 160 - used, "%s", close);
  return text;
}

// How a program writes the type.
static const char *type_text(Type type) {
  if (type == EMPTY) return "?";
  if (type == VOID) return "void";
  if (type == TEXT) return "string";
  if (type == BOOLEAN) return "bool";
  if (type < FIRST_ENUM) return number_name(type);
  const Definition *source = definition(layout(type));
  char *text = allocate(160);
  Type first = source->count ? source->members[0].payload : EMPTY;
  Type second = source->count > 1 ? source->members[1].payload : EMPTY;
  switch (source->kind) {
    case OPTION: snprintf(text, 160, "Option<%s>", type_text(first)); return text;
    case RESULT: snprintf(text, 160, "%s ! %s", type_text(first), type_text(second)); return text;
    case LIST: snprintf(text, 160, "%s[]", type_text(first)); return text;
    case ARRAY: snprintf(text, 160, "%s[%u]", type_text(first), source->length); return text;
    case METHOD: return "a method";
    default: break;
  }
  if (source->generic) return join_types(source->name, source->arguments, source->generic->scope.count, "<", ">");
  if (*source->name) return source->name;
  Type *parts = allocate(source->count * sizeof *parts);
  for (unsigned i = 0; i < source->count; i++) parts[i] = source->members[i].payload;
  return is_tuple(layout(type)) ? join_types("", parts, source->count, "(", ")") : "an anonymous struct";
}

static const char *bound_text(const Interface *interface, const Type *arguments) {
  return join_types(interface->item->name.text, arguments, interface->scope.count - 1, "<", ">");
}

static int same_types(const Type *a, const Type *b, unsigned count) {
  return !count || !memcmp(a, b, count * sizeof *a);
}

// The first limit that the arguments do not meet.
static const Bound *unmet_bound(const Scope *wanted, const Type *arguments, unsigned first, Span span, Bound *found) {
  for (unsigned i = first; i < wanted->count; i++)
    for (size_t j = 0; j < wanted->bounds[i].count; j++) {
      const Bound *bound = &wanted->bounds[i].items[j];
      unsigned count = bound->interface->scope.count - 1;
      Type *expected = allocate(count * sizeof *expected);
      for (unsigned k = 0; k < count; k++) expected[k] = replace(wanted, arguments, bound->arguments[k], span);
      const Type *actual = find_implementation(arguments[i], bound->interface, 1);
      if (actual && same_types(actual, expected, count)) continue;
      *found = (Bound){ bound->interface, expected };
      return bound;
    }
  return NULL;
}

// Returns the arguments of the interface, or NULL if the type does not
// implement it. Limited also requires the bounds of a generic impl.
static const Type *find_implementation(Type type, const Interface *interface, int limited) {
  type = layout(type);
  static const Type none[1];
  if (has_kind(type, PARAMETER)) {
    const Bounds *bounds = parameter_bounds(type);
    for (size_t i = 0; bounds && i < bounds->count; i++)
      if (bounds->items[i].interface == interface) return interface->scope.count > 1 ? bounds->items[i].arguments : none;
    return NULL;
  }
  const Generic *generic = type < FIRST_ENUM ? NULL : definition(type)->generic;
  for (size_t i = 0; i < implementation_count; i++) {
    const Implementation *impl = implementations[i];
    if (impl->interface != interface || impl->target != (generic ? generic->self : type)) continue;
    const Type *own = generic ? definition(type)->arguments : NULL;
    Bound missing;
    if (limited && generic && unmet_bound(&impl->scope, own, 0, (Span){0}, &missing)) return NULL;
    unsigned count = interface->scope.count - 1;
    if (!generic || !count) return count ? impl->arguments : none;
    Type *arguments = allocate(count * sizeof *arguments);
    for (unsigned j = 0; j < count; j++) arguments[j] = replace(&impl->scope, own, impl->arguments[j], (Span){0});
    return arguments;
  }
  return NULL;
}

static void require_bounds(const Scope *wanted, const Type *arguments, unsigned first, Span span) {
  // The checks on a generic function or type already cover its versions.
  if (instantiating || (active && active->origin != active)) return;
  if (!impls_ready) {
    BoundCheck check = { wanted, arguments, first, scope, span };
    APPEND(bound_checks, bound_check_count, bound_check_capacity, check);
    return;
  }
  Bound missing;
  const Bound *bound = unmet_bound(wanted, arguments, first, span, &missing);
  if (!bound) return;
  unsigned i = first;
  while (bound < wanted->bounds[i].items || bound >= wanted->bounds[i].items + wanted->bounds[i].count) i++;
  fail_at(span, "C321", "'%.100s' does not implement '%.100s'", type_text(arguments[i]),
          bound_text(missing.interface, missing.arguments));
}

// An impl also tells the arguments of its interface.
static void infer_from_bounds(Inference *in) {
  for (unsigned i = 0; i < in->scope->count; i++)
    for (size_t j = 0; in->types[i] && j < in->scope->bounds[i].count; j++) {
      const Bound *bound = &in->scope->bounds[i].items[j];
      const Type *actual = find_implementation(in->types[i], bound->interface, 0);
      for (unsigned k = 0; actual && k + 1 < bound->interface->scope.count; k++)
        infer(in, bound->arguments[k], actual[k], 0);
    }
}

// Evaluates a value whose expected type can depend on unknown types.
static Type inferred_value(Inference *in, const Expr *value, Type pattern, unsigned *group) {
  Type actual = expression_value(value, substitute(in, pattern, value->start), group);
  if (actual == VOID) fail_at(value->start, "C292", "void has no value to store");
  // The receiver of a method writes through its own view.
  if (is_struct(actual) && definition(actual)->tracking_receiver) actual = as_expected(actual, layout(actual), value->after);
  infer(in, pattern, actual, literal.constant);
  infer_from_bounds(in);
  return actual;
}

static void require_inferred(Inference *in, const char *name, Span span) {
  infer_from_bounds(in);
  for (unsigned i = 0; i < in->scope->count; i++)
    for (size_t j = 0; in->types[i] && j < in->scope->bounds[i].count; j++) {
      const Interface *interface = in->scope->bounds[i].items[j].interface;
      if (!find_implementation(in->types[i], interface, 0))
        fail_at(span, "C321", "'%.100s' does not implement '%.100s'", type_text(in->types[i]), interface->item->name.text);
    }
  for (unsigned i = 0; i < in->scope->count; i++)
    if (!in->types[i])
      fail_at(span, "C316", "Cannot infer '%s'. Write the types, as in %s<int>", in->scope->names[i], name);
  require_bounds(in->scope, in->types, 0, span);
}

static void explicit_types(Inference *in, const TypeNode *node, unsigned known) {
  if (!node) return;
  unsigned count = in->scope->count - known;
  if (node->parameter_count != count)
    fail_at(node->name.span, "C315", "'%s' needs %u type argument%s", node->name.text, count, count == 1 ? "" : "s");
  for (unsigned i = 0; i < count; i++) in->types[known + i] = value_annotation(node->parameters[i]);
}

static unsigned instantiate_function(Function *origin, const Type *arguments, Span span) {
  size_t size = origin->scope.count * sizeof *arguments;
  for (size_t i = 0; i < function_count; i++)
    if (functions[i]->origin == origin && !memcmp(functions[i]->scope.types, arguments, size)) return i;
  check_nesting(origin->name, arguments, origin->scope.count, span);
  Scope version = origin->scope;
  version.types = memcpy(allocate(size), arguments, size);
  Type owner = origin->owner;
  if (has_kind(owner, PARAMETER)) owner = arguments[0];
  else if (owner >= FIRST_ENUM && definition(owner)->generic) owner = instantiate_type(definition(owner)->generic, arguments, span);
  unsigned outer = module;
  module = origin->module;
  declare_function(origin->node, owner, origin->position, version, origin);
  module = outer;
  return function_count - 1;
}

// The receiver of a bound call is already on the operand stack. Unknown
// types come from the owner of a method, the context and the arguments.
static Type generic_call(Method method, const Expr *node, Type receiver, int bound, const TypeNode *types_node, Type hint) {
  Function *origin_function = method.function;
  Inference in = start_inference(&origin_function->scope);
  for (unsigned i = 0; i < method.count; i++) in.types[i] = method.known[i];
  explicit_types(&in, types_node, method.count);
  if (hint) infer(&in, origin_function->result, hint, 1);
  if (bound) escape(origin);
  size_t first = bound, count = origin_function->count;
  Type *actuals = allocate(count * sizeof *actuals);
  Literal *sources = allocate(count * sizeof *sources);
  for (size_t i = first; i < count; i++) {
    if (i - first >= node->argument_count) fail_at(node->close, i == first ? "C104" : "C100", i == first ? "Expected an expression" : "Expected ','");
    unsigned group;
    Type pattern = origin_function->parameters[i];
    actuals[i] = inferred_value(&in, node->arguments[i - first], layout(pattern) != pattern && !i ? layout(pattern) : pattern, &group);
    sources[i] = literal;
    escape(group);
  }
  if (node->argument_count > count - first) fail_at(unexpected_argument(node, count - first), "C100", "Expected ')'");
  require_inferred(&in, origin_function->name, node->start);
  unsigned target = instantiate_function(origin_function, in.types, node->start);
  Function *fn = functions[target];
  for (size_t i = first; i < count; i++) {
    Span after = node->arguments[i - first]->after;
    Type actual = adapt(actuals[i], &sources[i], fn->parameters[i]);
    if (!i && fn->receiver && layout(actual) == fn->owner) check_receiver(actual, target, after);
    else if (as_expected(actual, fn->parameters[i], after) != fn->parameters[i])
      fail_at(after, "C210", "Wrong type for argument %zu of '%s'", i + 1 - first, fn->name);
  }
  if (bound) check_receiver(receiver, target, node->start);
  use_function(target, node->start);
  emit(IR_CALL, fn->result, node->mark)->index = target;
  origin = is_struct(fn->result) && !fn->fallible ? new_group(fn) : 0;
  return fn->result;
}

static Type call(unsigned index, const Expr *node, int bound, int indirect) {
  Function *fn = functions[index];
  unsigned receiver_group = bound ? origin : 0;
  // A bound call already has its receiver on the operand stack.
  size_t first = bound ? 1 : 0;
  // With a single reference input and a scalar return, the callee can
  // only keep that object through a global. Check that when moving it.
  unsigned references = bound;
  for (size_t i = first; i < fn->count; i++) references += fn->parameters[i] >= FIRST_ENUM;
  int borrows = references == 1 && fn->result < FIRST_ENUM;
  if (bound) lend(receiver_group, borrows, index);
  if (!indirect) use_function(index, node->start);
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
    lend(group, borrows, index);
    if (receiver) {
      if (layout(actual) == fn->owner) {
        check_receiver(actual, index, argument->after);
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
  origin = is_struct(fn->result) && !fn->fallible ? new_group(fn) : 0;
  return fn->result;
}

// An open receiver is a generic type whose arguments are not known.
static Type method_call(Type receiver, int open, const Expr *node, int bound, Chain *chain) {
  Name name = node->name;
  Type owner = layout(receiver);
  const char *type = owner < FIRST_ENUM || !definition(owner)->name ? type_text(owner) : definition(owner)->name;
  Method found = find_method(owner, name.text);
  Function *method = found.function;
  if (!method && has_kind(owner, PARAMETER) && parameter_bounds(owner)->count)
    fail_at(name.span, "C256", "No interface of '%s' has the method '%s'", type, name.text);
  if (!method) fail_at(name.span, "C256", "Unknown method '%s' of '%s'", name.text, type);
  if (method->restricted && !inside_impl(owner))
    fail_at(name.span, "C269", "Method '%s' is private to '%s'", name.text, type);
  if (bound && !method->receiver)
    fail_at(name.span, "C259", "Call '%s.%s' on the type", type, name.text);
  const Expr *arguments = upcoming(chain, EXPR_CALL);
  if (open) found.count = 0;
  if (method->scope.count > found.count) {
    if (!arguments) fail_at(name.span, "C316", "Call the generic method '%s' directly", name.text);
    chain->next++;
    return generic_call(found, arguments, receiver, bound, node->type, final_type(chain));
  }
  if (node->type) fail_at(name.span, "C315", "'%s' has no type parameters", name.text);
  unsigned index = found.index;
  if (found.count) {
    require_bounds(&method->scope, found.known, 0, name.span);
    index = instantiate_function(method, found.known, name.span);
    method = functions[index];
  }
  if (bound) check_receiver(receiver, index, name.span);
  if (arguments) {
    chain->next++;
    return call(index, arguments, bound, 0);
  }
  if (!is_struct(owner)) fail_at(name.after, "C316", "Call the method '%s'. Only methods of structs can be stored", name.text);
  use_function(index, name.span);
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

// Without arguments the type is a generic enum, and they are inferred.
static Type constructor(Type type, int open, Chain *chain, Span after) {
  if (!is_enum(type)) fail_at(after, "C245", "Expected an enum");
  Name name = require(chain, EXPR_MEMBER, after, '.')->name;
  unsigned tag = member_index(type, name);
  const Variant *variant = &definition(type)->members[tag];
  const Expr *arguments = NULL;
  unsigned count = 0;
  if (variant->payload) {
    arguments = require(chain, EXPR_CALL, name.after, '(');
    count = variant->parts ? variant->part_count : 1;
    if (count == 1) only_argument(arguments);
    if (arguments->argument_count != count)
      fail_at(arguments->close, "C290", "Variant '%s' takes %u values", variant->name, count);
  } else if (upcoming(chain, EXPR_CALL)) {
    fail_at(name.after, "C235", "This variant takes no value");
  }
  static const Scope closed;
  Inference in = start_inference(open ? &definition(type)->generic->scope : &closed);
  if (open) infer(&in, type, final_type(chain), 1);
  Type *actuals = allocate(count * sizeof *actuals);
  Literal *sources = allocate(count * sizeof *sources);
  for (unsigned i = 0; i < count; i++) {
    Type part = variant->parts ? variant->parts[i] : variant->payload;
    actuals[i] = open ? inferred_value(&in, arguments->arguments[i], part, NULL)
                      : expected_expression(arguments->arguments[i], part);
    sources[i] = literal;
  }
  if (open) {
    require_inferred(&in, definition(type)->name, name.span);
    type = instantiate_type(definition(type)->generic, in.types, name.span);
    variant = &definition(type)->members[tag];
  }
  unsigned *order = allocate(count * sizeof *order);
  for (unsigned i = 0; i < count; i++) {
    Type part = variant->parts ? variant->parts[i] : variant->payload;
    Span end = arguments->arguments[i]->after;
    if (as_expected(open ? adapt(actuals[i], &sources[i], part) : actuals[i], part, end) != part)
      fail_at(end, "C234", "Wrong variant payload type");
    order[i] = i;
  }
  if (variant->boxed) {
    Instruction *record = emit(IR_STRUCT, variant->payload, name.span);
    record->order = order;
    record->count = count;
  }
  return construct(type, tag, name.span);
}

static Type standard_constructor(const Expr *node, Chain *chain) {
  const char *name = node->name.text;
  Kind kind = same(name, "Some") || same(name, "None") ? OPTION : RESULT;
  unsigned tag = same(name, "None") || same(name, "Err");
  Type type = expected_type;
  Type payload = EMPTY;
  Span after = node->name.after;
  if (kind != OPTION || !tag) {
    const Expr *arguments = require(chain, EXPR_CALL, after, '(');
    after = arguments->after;
    Type inner = has_kind(type, kind) ? payload_type(type, tag) : EMPTY;
    if (inner == VOID && !arguments->argument_count) {
      emit(IR_UNIT, VOID, node->start);
      payload = VOID;
    } else {
      payload = expected_expression(only_argument(arguments), inner);
    }
  } else if (upcoming(chain, EXPR_CALL)) {
    fail_at(after, "C235", "This variant takes no value");
  }
  if (kind == OPTION && !tag) type = standard_enum(OPTION, payload, EMPTY, after);
  else if (!has_kind(type, kind)) fail_at(after, "C239", "Specify the enum type or use a typed return");
  if (payload_type(type, tag) != payload) fail_at(after, "C234", "Wrong variant payload type");
  return construct(type, tag, node->name.span);
}

// The type of a generic struct is inferred when it is open.
static Type struct_literal(Type type, int open, Type hint, const Expr *node) {
  Definition *record = definition(type);
  if (!inside_impl(type)) {
    for (unsigned i = 0; i < record->count; i++)
      if (record->members[i].restricted)
        fail_at(node->start, "C268", "Only impl %s can construct this struct", record->name);
  }
  unsigned *order = allocate(node->field_count * sizeof *order);
  unsigned char *seen = allocate(record->count);
  static const Scope closed;
  Inference in = start_inference(open ? &record->generic->scope : &closed);
  if (open) infer(&in, type, hint, 1);
  Type *actuals = allocate(node->field_count * sizeof *actuals);
  Literal *sources = allocate(node->field_count * sizeof *sources);
  for (size_t i = 0; i < node->field_count; i++) {
    const FieldValue *value = &node->fields[i];
    unsigned index = member_index(type, value->name);
    Variant *field = &record->members[index];
    if (seen[index]) fail_at(value->name.after, "C252", "Duplicate field '%s'", field->name);
    seen[index] = 1;
    order[i] = index;
    if (open) {
      actuals[i] = inferred_value(&in, value->value, field->payload, NULL);
      sources[i] = literal;
    } else if (expected_expression(value->value, field->payload) != field->payload) {
      fail_at(value->value->after, "C253", "Wrong type for field '%s'", field->name);
    }
  }
  for (unsigned i = 0; i < record->count; i++)
    if (!seen[i]) fail_at(node->close, "C254", "Missing field '%s'", record->members[i].name);
  if (open) {
    require_inferred(&in, record->name, node->start);
    type = instantiate_type(record->generic, in.types, node->start);
    for (size_t i = 0; i < node->field_count; i++) {
      Type field = payload_type(type, order[i]);
      Span end = node->fields[i].value->after;
      if (as_expected(adapt(actuals[i], &sources[i], field), field, end) != field)
        fail_at(end, "C253", "Wrong type for field '%s'", record->members[order[i]].name);
    }
  }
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
    if (payload == VOID) fail_at(value->value->start, "C292", "void has no value to store");
    fields[order[i]].payload = payload;
  }
  Type type = intern_shape(fields, node->field_count);
  Instruction *instruction = emit(IR_STRUCT, type, node->start);
  instruction->order = order;
  instruction->count = node->field_count;
  return type;
}

static int discard_value(const Expr *node);

// Returns EMPTY when the body always exits. A block without a final value
// produces void. A discarded body leaves nothing on the operand stack.
static Type body_value(const Body *body, Type expected, int discarded, int *exits) {
  *exits = FALLTHROUGH;
  block_level++;
  for (size_t i = 0; i < body->count; i++) {
    if (!(*exits & FALLTHROUGH)) fail_at(body->statements[i]->start, "C214", "Unreachable statement");
    *exits = (*exits & ~FALLTHROUGH) | statement(body->statements[i]);
  }
  Type result = EMPTY;
  if (!(*exits & FALLTHROUGH)) {
    if (body->value) fail_at(body->value->start, "C214", "Unreachable statement");
  } else if (discarded) {
    if (body->value) *exits = (*exits & ~FALLTHROUGH) | discard_value(body->value);
  } else if (body->value) {
    result = expected_expression(body->value, expected);
  } else {
    emit(IR_UNIT, VOID, body->close);
    result = VOID;
  }
  block_level--;
  return result;
}

static const char pattern_reason[] = "it comes from a pattern";

// Returns the slot of the payload. Values stored in a record go through a
// hidden variable that unpack_payload reads inside the selected branch.
static unsigned bind_payload(const Pattern *pattern, const Variant *variant) {
  unsigned count = variant->parts ? variant->part_count : 1;
  if (!pattern->binding_count) fail_at(pattern->open, "C100", "Expected '('");
  if (pattern->binding_count != count)
    fail_at(pattern->open, "C290", "Variant '%s' has %u values", variant->name, count);
  for (size_t i = 0; i < count; i++)
    for (size_t j = 0; j < i; j++)
      if (same(pattern->bindings[i].text, pattern->bindings[j].text) && !same(pattern->bindings[i].text, "_"))
        fail_at(pattern->bindings[i].span, "C206", "Duplicate variable '%s'", pattern->bindings[i].text);
  Local local = variant->boxed ? (Local){ .name = "" } : fixed_binding(pattern->bindings[0], pattern_reason);
  local.type = variant->payload;
  return add_local(local);
}

static void unpack_payload(const Pattern *pattern, const Variant *variant, unsigned slot) {
  if (!variant->boxed) return;
  for (unsigned i = 0; i < variant->part_count; i++) {
    Name name = pattern->bindings[i];
    Local local = fixed_binding(name, pattern_reason);
    local.type = variant->parts[i];
    emit(IR_GET, variant->payload, name.span)->index = slot;
    emit(IR_FIELD, local.type, name.span)->index = i;
    emit(IR_SET, local.type, name.span)->index = add_local(local);
  }
}

static int names_type(Name name, const Definition *type) {
  if (type->generic) return find_generic(name.text) == type->generic;
  const Import *import = find_import(name.text);
  if (import) return import->module == type->module && same(import->name, type->name);
  return (type->module == module || type->module == BUILTIN || type->kind != ENUM) && same(name.text, type->name);
}

static Type match_expression(const Expr *node, int discarded, int *exits) {
  Type subject = expected_expression(node->right, EMPTY);
  if (!is_enum(subject))
    fail_at(node->right->after, "C245", "Match expects an enum");
  Definition *type = definition(subject);
  Instruction *instruction = emit(IR_MATCH, EMPTY, node->start);
  instruction->cases = allocate(type->count * sizeof(Case));
  unsigned char *seen = allocate(type->count);
  Type result = EMPTY;
  *exits = 0;
  for (size_t i = 0; i < node->arm_count; i++) {
    const Pattern *pattern = &node->arms[i].pattern;
    const Body *body = &node->arms[i].body;
    if (pattern->qualifier.text && !names_type(pattern->qualifier, type))
      fail_at(pattern->start, "C246", "Expected a variant of '%s'", type->name);
    unsigned tag = member_index(subject, pattern->variant);
    Variant *variant = &type->members[tag];
    if (seen[tag]) fail_at(pattern->start, "C247", "Duplicate match arm '%s'", variant->name);
    seen[tag] = 1;
    size_t saved = local_count;
    Case *arm = &instruction->cases[instruction->count++];
    *arm = (Case){ .tag = tag, .payload = layout(variant->payload) };
    if (variant->payload) arm->slot = bind_payload(pattern, variant);
    else if (pattern->binding_count) fail_at(pattern->open, "C235", "This variant takes no value");
    Region *outer = enter(&arm->body);
    if (variant->payload) unpack_payload(pattern, variant, arm->slot);
    int arm_exits;
    Type value = body_value(body, result ? result : expected_type, discarded, &arm_exits);
    region = outer;
    *exits |= arm_exits;
    if (value && result && result != value)
      fail_at(body->start, "C248", "Match arms must produce the same type");
    if (value) result = value;
    local_count = saved;
  }
  for (unsigned i = 0; i < type->count; i++)
    if (!seen[i]) fail_at(node->close, "C249", "Missing match arm '%s'", type->members[i].name);
  if (discarded) return EMPTY;
  if (!result) result = expected_type;
  if (!result) fail_at(node->after, "C250", "Cannot infer the type of a match without values");
  instruction->type = layout(result);
  return result;
}

static Type match_value(const Expr *node, int discarded, int *exits) {
  size_t outer = move_floor;
  move_floor = local_count;
  Type result = match_expression(node, discarded, exits);
  move_floor = outer;
  origin = 0;
  return result;
}

static Type fresh(Type type) {
  origin = new_group(NULL);
  return type;
}

static void reject_parameter(Type type, const char *use, Span span) {
  if (!has_kind(type, PARAMETER)) return;
  const Bounds *bounds = parameter_bounds(type);
  if (bounds && bounds->count)
    fail_at(span, "C320", "The interfaces of '%s' do not let this function %s", definition(type)->name, use);
  fail_at(span, "C320", "'%s' can be any type, so this function cannot %s", definition(type)->name, use);
}

static void format_number(Type type, Span span) {
  if ((is_number(type) || type == CHAR) && !is_printable(type)) emit(IR_FORMAT, TEXT, span)->operand = type;
}

static const char *builtin_module(const char *name) {
  if (same(name, "console")) return "std/console";
  return same(name, "stdin") || same(name, "stdout") || same(name, "stderr") ? "std/io" : NULL;
}

static Type stream_method(const char *name, const Expr *node, Chain *chain) {
  Name method = require(chain, EXPR_MEMBER, node->name.after, '.')->name;
  int input = same(name, "stdin"), log = same(name, "console");
  const char *expected = input ? "read_line" : log ? "log" : "write_line";
  if (!same(method.text, expected)) fail_at(method.span, "C102", "Expected '%s'", expected);
  const Expr *arguments = require(chain, EXPR_CALL, method.after, '(');
  if (input) {
    if (arguments->argument_count) fail_at(unexpected_argument(arguments, 0), "C100", "Expected ')'");
    require(chain, EXPR_AWAIT, arguments->after, '.');
    emit(IR_READ_LINE, LINE_RESULT, node->start);
    return LINE_RESULT;
  }
  const Expr *argument = only_argument(arguments);
  Type type = expected_expression(argument, EMPTY);
  if (is_list(type)) fail_at(argument->after, "C236", "Print the elements of a list one by one or use join");
  reject_parameter(type, "print it", argument->start);
  if (type >= FIRST_ENUM) fail_at(argument->after, "C236", "Use if let to inspect an enum");
  if (type == VOID) fail_at(argument->start, "C292", "void has no value to print");
  if (!log && type != TEXT) fail_at(argument->start, "C208", "write_line expects a string");
  format_number(type, argument->start);
  emit(same(name, "stderr") ? IR_WRITE_ERROR : IR_WRITE, WRITE_RESULT, node->start);
  origin = 0;
  return WRITE_RESULT;
}

static int contains_all(Type from, Type to) {
  return is_float(to) || (!is_float(from) && number_widens(from, to));
}

// A conversion that can lose the value returns a Result.
static Type conversion(Type to, const Expr *node) {
  const Expr *argument = only_argument(node);
  Type from = expected_expression(argument, EMPTY);
  origin = 0;
  if (from == TEXT)
    fail_at(argument->start, "C296", "Use %s.parse(text) to read a number", number_name(to));
  if (!is_number(from) && from != CHAR) fail_at(argument->start, "C296", "Expected a number to convert");
  if (from != to && ((from == CHAR && is_float(to)) || (to == CHAR && is_float(from))))
    fail_at(argument->start, "C296", "Only integers convert to and from char");
  if (from == to) return to;
  int safe = contains_all(from, to);
  Type result = safe ? to : standard_enum(RESULT, to, CAST_ERROR, node->mark);
  emit(safe ? IR_CONVERT : IR_CONVERT_CHECKED, result, node->mark)->operand = from;
  return result;
}

static Type number_member(Type type, Chain *chain, Span after) {
  Name name = require(chain, EXPR_MEMBER, after, '.')->name;
  if (type == CHAR) fail_at(name.span, "C102", "Convert with char(...)");
  int smallest = same(name.text, "min");
  if (is_integer(type) && (smallest || same(name.text, "max"))) {
    Instruction *limit = emit(IR_INTEGER, type, name.span);
    limit->number = smallest ? number_minimum(type) : number_maximum(type);
    return type;
  }
  int parse = same(name.text, "parse");
  if (!parse && (!is_integer(type) || !same(name.text, "wrap")))
    fail_at(name.span, "C102", "Expected %s", is_integer(type) ? "'parse', 'wrap', 'min' or 'max'" : "'parse'");
  const Expr *argument = only_argument(require(chain, EXPR_CALL, name.after, '('));
  Type from = expected_expression(argument, EMPTY);
  origin = 0;
  if (parse) {
    if (from != TEXT) fail_at(argument->start, "C208", "parse expects a string");
    Type result = standard_enum(RESULT, type, PARSE_ERROR, name.after);
    emit(IR_PARSE, result, name.span);
    return result;
  }
  if (!is_integer(from)) fail_at(argument->start, "C296", "wrap expects an integer");
  if (from != type) emit(IR_WRAP, type, name.span)->operand = from;
  return type;
}

static Type name_expression(const Expr *node, Chain *chain) {
  Name name = node->name;
  size_t slot = find_local(name.text);
  if (slot < local_count) {
    Local *local = &locals[slot];
    require_live(local, name.span);
    origin = local->group;
    Instruction *instruction = emit(IR_GET, local->type, name.span);
    instruction->index = slot;
    if (local->variable) instruction->global = &local->variable->global;
    return local->type;
  }
  Variable *variable = find_global(name.text);
  if (variable) {
    use_global(variable);
    emit(IR_GET, variable->global.type, name.span)->global = &variable->global;
    return variable->global.type;
  }
  int member = upcoming(chain, EXPR_MEMBER) != NULL;
  if (same(name.text, "Some") || same(name.text, "None") || same(name.text, "Ok") || same(name.text, "Err"))
    return standard_constructor(node, chain);
  const Import *import = find_import(name.text);
  if (import && import->module == BUILTIN) return stream_method(import->name, node, chain);
  if (member && builtin_module(name.text))
    fail_at(name.span, "C207", "Import '%s' from \"%s\" first", name.text, builtin_module(name.text));
  Generic *generic = member ? find_generic(name.text) : NULL;
  // Without arguments, infer them from the values and the context.
  int open = generic && !node->type;
  if (open && generic->item->kind == ITEM_ALIAS) applied_type(generic, &(TypeNode){ .name = name });
  Type named = !generic ? named_type(name) : open ? generic->self : applied_type(generic, node->type);
  Type number = number_type(name.text);
  // A variant goes before a method, and int.max before one of an interface.
  if (!named && member) named = number ? number : same(name.text, "string") ? TEXT : same(name.text, "bool") ? BOOLEAN : EMPTY;
  const char *method = member ? chain->nodes[chain->next]->name.text : NULL;
  int variant = is_enum(named) && member && find_member(named, method) >= 0;
  int parameter = 0;
  for (unsigned i = 0; i < scope.count; i++) parameter |= same(name.text, scope.names[i]);
  int limit = is_number(named) && !parameter && member && (same(method, "min") || same(method, "max") || same(method, "parse") || same(method, "wrap"));
  if (named && member && !variant && !limit && !is_struct(named) && find_method(named, method).function)
    return method_call(named, open, require(chain, EXPR_MEMBER, name.after, '.'), 0, chain);
  if (named >= FIRST_ENUM && member) {
    if (!generic && node->type) fail_at(name.span, "C315", "'%s' has no type parameters", name.text);
    if (is_enum(named)) return constructor(named, open, chain, name.after);
    if (!is_struct(named)) {
      reject_parameter(named, "use its members", name.span);
      fail_at(name.span, "C215", "Expected a struct or an enum");
    }
    return method_call(named, open, require(chain, EXPR_MEMBER, name.after, '.'), 0, chain);
  }
  unsigned index;
  const Expr *arguments = upcoming(chain, EXPR_CALL);
  if (arguments && find_function(EMPTY, name.text, &index)) {
    chain->next++;
    if (functions[index]->scope.count) return generic_call((Method){ .function = functions[index], .index = index }, arguments, EMPTY, 0, node->type, final_type(chain));
    if (node->type) fail_at(name.span, "C315", "'%s' has no type parameters", name.text);
    return call(index, arguments, 0, 0);
  }
  if (is_number(named) || named == CHAR) number = named;
  if (number && member) return number_member(number, chain, name.after);
  if (number && arguments) {
    chain->next++;
    return conversion(number, arguments);
  }
  if (member && find_interface(name.text))
    fail_at(name.span, "C325", "'%s' is an interface. Call its methods on a type or a value", name.text);
  if (same(name.text, "this")) fail_at(name.span, "C260", "No 'this' receiver in this function");
  fail_at(name.span, "C001", "Unknown variable '%s'", name.text);
}

static Type interpolation(const Expr *node) {
  for (size_t i = 0; i < node->argument_count; i++) {
    const Expr *part = node->arguments[i];
    Type type = expected_expression(part, EMPTY);
    reject_parameter(type, "print it", part->start);
    if (!type || type >= VOID)
      fail_at(part->start, "C293", "Only numbers, bool, char and string values fit in a string");
    format_number(type, part->start);
  }
  emit(IR_CONCAT, TEXT, node->start)->index = node->argument_count;
  origin = 0;
  return TEXT;
}

static Type unary(const Expr *node) {
  Type type = expression(node->right);
  int operator = node->operator;
  origin = 0;
  if (operator == '!') {
    if (type != BOOLEAN) fail_at(node->mark, "C204", "Operator '!' expects a bool operand");
    literal.constant = 0;
    emit(IR_NOT, type, node->mark);
    return type;
  }
  if (!is_number(type) || (operator == '~' ? is_float(type) : is_unsigned(type)))
    fail_at(node->mark, "C204", "Operator '%c' expects %s operand", operator,
            operator == '~' ? "an integer" : "a signed number");
  emit(operator == '~' ? IR_BIT_NOT : IR_NEGATE, type, node->mark);
  return type;
}

// Change the type of a literal and of the operations inside it.
static Type adapt(Type type, const Literal *source, Type expected) {
  if (!source->constant || type == expected || !is_number(expected)) return type;
  if (is_float(type) && !is_float(expected)) return type;
  Instruction *first = source->before ? source->before->next : region->first;
  for (Instruction *i = first;; i = i->next) {
    if (is_float(expected) && i->op >= IR_BIT_AND && i->op <= IR_BIT_NOT) return type;
    if (i == source->last) break;
  }
  for (Instruction *i = first;; i = i->next) {
    i->type = expected;
    if (i->op == IR_INTEGER) {
      if (is_float(expected)) {
        i->op = IR_REAL;
        i->real = i->flag ? (double)(uint64_t)i->number : (double)i->number;
      } else if (!number_fits(i->number, i->flag, expected)) {
        fail_at(i->span, "C003", "Integer out of range for %s", number_name(expected));
      }
    }
    if (i->op == IR_REAL && expected == F32) {
      i->real = (float)i->real;
      if (i->real > FLT_MAX || i->real < -FLT_MAX) fail_at(i->span, "C003", "Number out of range for f32");
    }
    if (i->op == IR_NEGATE && is_unsigned(expected))
      fail_at(i->span, "C204", "Operator '-' expects a signed number operand");
    if (i == source->last) return expected;
  }
}

// Give a literal the type of the value beside it.
static void unify(Type *left, const Literal *first, Type *right, const Literal *second) {
  if (first->constant && !(second->constant && is_float(*left))) *left = adapt(*left, first, *right);
  else *right = adapt(*right, second, *left);
}

static Type tuple_literal(const Expr *node, Type expected) {
  unsigned count = node->argument_count;
  if (node->argument_count > MAX_MEMBERS) fail_at(node->start, "C230", "Too many values");
  int known = is_tuple(expected) && definition(expected)->count == count;
  Type *parts = allocate(count * sizeof *parts);
  unsigned *order = allocate(count * sizeof *order);
  for (unsigned i = 0; i < count; i++) {
    parts[i] = expected_expression(node->arguments[i], known ? payload_type(expected, i) : EMPTY);
    if (parts[i] == VOID) fail_at(node->arguments[i]->start, "C292", "void has no value to store");
    order[i] = i;
  }
  Type type = tuple_type(parts, count);
  Instruction *instruction = emit(IR_STRUCT, type, node->start);
  instruction->order = order;
  instruction->count = count;
  return type;
}

// Lists infer their element from the values. A literal number adapts to them.
static Type list_literal(const Expr *node, Type expected) {
  int known = is_list(expected);
  Type element = known ? payload_type(expected, 0) : EMPTY;
  size_t count = node->argument_count;
  if (!count && !known) fail_at(node->start, "C299", "Write the type of an empty list, as in let a: int[] = [];");
  Literal *sources = allocate(count * sizeof *sources);
  Type *parts = allocate(count * sizeof *parts);
  int constant = 1;
  for (size_t i = 0; i < count; i++) {
    const Expr *value = node->arguments[i];
    parts[i] = expected_expression(value, element);
    if (parts[i] == VOID) fail_at(value->start, "C292", "void has no value to store");
    sources[i] = literal;
    if (known) continue;
    if (!element || (constant && (!literal.constant || (is_float(parts[i]) && !is_float(element))))) element = parts[i];
    constant &= literal.constant;
  }
  for (size_t i = 0; i < count; i++)
    if (adapt(parts[i], &sources[i], element) != element)
      fail_at(node->arguments[i]->after, "C305", "All the elements must have the same type");
  unsigned length = known ? definition(expected)->length : 0;
  if (length && length != count)
    fail_at(node->close, "C300", "Expected %u values but found %zu", length, count);
  Type type = known ? expected : list_type(element, 0);
  emit(IR_LIST, type, node->start)->count = count;
  origin = 0;
  return type;
}

// Copies of the value would share anything that can change.
static int is_mutable(Type type, unsigned char *seen) {
  if (type < FIRST_ENUM || seen[type - FIRST_ENUM]) return 0;
  seen[type - FIRST_ENUM] = 1;
  if (!is_enum(type) && !is_tuple(type)) return 1;
  Definition *owner = definition(type);
  for (unsigned i = 0; i < owner->count; i++)
    if (is_mutable(owner->members[i].payload, seen)) return 1;
  return 0;
}

static Type fill_literal(const Expr *node, Type expected) {
  int known = is_list(expected);
  const Expr *value = node->arguments[0], *count = node->right;
  Type element = known ? payload_type(expected, 0) : EMPTY;
  Type actual = expected_expression(value, element);
  if (actual == VOID) fail_at(value->start, "C292", "void has no value to store");
  if (known && actual != element) fail_at(value->after, "C305", "All the elements must have the same type");
  if (is_mutable(actual, allocate(type_count)))
    fail_at(value->start, "C306", "Every position would share the same value. Add them in a loop");
  unsigned length = known ? definition(expected)->length : 0;
  if (length && (count->kind != EXPR_INTEGER || count->negative || count->number != length))
    fail_at(count->start, "C300", "Expected the length %u of the array", length);
  if (expected_expression(count, INTEGER) != INTEGER) fail_at(count->after, "C303", "Expected an int length");
  Type type = known ? expected : list_type(actual, 0);
  emit(IR_FILL, type, node->start);
  origin = 0;
  return type;
}

static Type primary(const Expr *node, Chain *chain) {
  switch (node->kind) {
    case EXPR_INTEGER: {
      Instruction *number = emit(IR_INTEGER, INTEGER, node->start);
      number->number = (int64_t)(node->negative ? 0 - node->number : node->number);
      number->flag = !node->negative && node->number > INT64_MAX;
      if (number->flag) APPEND(large_literals, large_count, large_capacity, number);
      literal.constant = 1;
      return INTEGER;
    }
    case EXPR_FLOAT:
      emit(IR_REAL, F64, node->start)->real = node->real;
      literal.constant = 1;
      return F64;
    case EXPR_CHARACTER:
      emit(IR_INTEGER, CHAR, node->start)->number = (int64_t)node->number;
      return CHAR;
    case EXPR_LIST: return list_literal(node, expected_type);
    case EXPR_FILL: return fill_literal(node, expected_type);
    case EXPR_TUPLE: return fresh(tuple_literal(node, expected_type));
    case EXPR_TEXT:
      emit(IR_TEXT, TEXT, node->start)->text = node->text;
      return TEXT;
    case EXPR_BOOLEAN:
      emit(IR_BOOLEAN, BOOLEAN, node->start)->number = node->number;
      return BOOLEAN;
    case EXPR_INTERPOLATION: return interpolation(node);
    case EXPR_UNARY: return unary(node);
    case EXPR_TYPE:
      return constructor(annotation(node->type), 0, chain, node->type->name.after);
    case EXPR_STRUCT: {
      if (!node->name.text) return fresh(anonymous_literal(node));
      Generic *generic = find_generic(node->name.text);
      if (node->type && !generic) fail_at(node->start, "C315", "'%s' has no type parameters", node->name.text);
      int open = generic && !node->type && generic->item->kind == ITEM_TYPE;
      Type type = open ? generic->self : generic ? applied_type(generic, node->type ? node->type : &(TypeNode){ .name = node->name })
                       : named_type(node->name);
      reject_parameter(type, "construct it", node->start);
      if (!is_struct(type)) fail_at(node->start, "C001", "Unknown variable '%s'", node->name.text);
      if (is_tuple(type)) fail_at(node->start, "C297", "Write a tuple as (a, b)");
      return fresh(struct_literal(layout(type), open, final_type(chain), node));
    }
    case EXPR_MATCH: {
      int exits;
      return match_value(node, 0, &exits);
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
    Local variable = fixed_binding(error_name, pattern_reason);
    variable.type = error;
    instruction->flag = 1;
    instruction->index = add_local(variable);
  }
  Region *outer = enter(&instruction->body);
  int exits;
  Type value = body_value(body, success, 0, &exits);
  if (value && value != success)
    fail_at(body->value ? body->value->after : body->close, "C209", "Fallback must match the success type");
  region = outer;
  local_count = saved;
  move_floor = floor;
  return success;
}

static const struct { int token; const char *text; Operation op; } operators[] = {
  { '+', "+", IR_ADD }, { '-', "-", IR_SUBTRACT }, { '*', "*", IR_MULTIPLY }, { '/', "/", IR_DIVIDE },
  { '%', "%", IR_REMAINDER }, { '&', "&", IR_BIT_AND }, { '|', "|", IR_BIT_OR }, { '^', "^", IR_BIT_XOR },
  { SHIFT_LEFT, "<<", IR_SHIFT_LEFT }, { SHIFT_RIGHT, ">>", IR_SHIFT_RIGHT },
  { EQUAL, "==", IR_EQUAL }, { DIFFERENT, "!=", IR_DIFFERENT }, { '<', "<", IR_LESS },
  { LESS_EQUAL, "<=", IR_LESS_EQUAL }, { '>', ">", IR_GREATER }, { GREATER_EQUAL, ">=", IR_GREATER_EQUAL },
};

static void require_same_number(Type left, Type right, const char *operator, Span span) {
  if (left == right || !is_number(left) || !is_number(right)) return;
  if (contains_all(right, left) || contains_all(left, right)) {
    // Suggest the direction that always succeeds.
    Type target = contains_all(right, left) && !(is_float(right) && !is_float(left)) ? left : right;
    if (is_float(left) && is_float(right)) target = F64;
    fail_at(span, "C295", "Operator '%s' got %s and %s. Convert one side with %s(...)", operator,
            number_name(left), number_name(right), number_name(target));
  }
  fail_at(span, "C295", "Operator '%s' got %s and %s. Convert both sides to one type", operator,
          number_name(left), number_name(right));
}

static Type arithmetic(Type left, Type right, int operator, Span span) {
  if (operator == '+' && left == TEXT && right == TEXT) {
    emit(IR_CONCAT, TEXT, span)->index = 2;
    return TEXT;
  }
  unsigned i = 0;
  while (operators[i].token != operator) i++;
  require_same_number(left, right, operators[i].text, span);
  int bits = operators[i].op >= IR_BIT_AND;
  if (left != right || !(bits ? is_integer(left) : is_number(left)))
    fail_at(span, "C204", "Operator '%s' expects %s", operators[i].text,
            operator == '+' ? "two numbers or two strings" : bits ? "integer operands" : "two numbers");
  emit(operators[i].op, left, span);
  return left;
}

static Type logical(Type left, const Expr *node) {
  int both = node->operator == AND;
  Instruction *instruction = emit(both ? IR_AND : IR_OR, BOOLEAN, node->mark);
  // The right side may not run, so it cannot transfer outer variables.
  size_t floor = move_floor;
  move_floor = local_count;
  Region *outer = enter(&instruction->body);
  Type right = expression(node->right);
  region = outer;
  move_floor = floor;
  if (left != BOOLEAN || right != BOOLEAN)
    fail_at(node->mark, "C204", "Operator '%s' expects bool operands", both ? "&&" : "||");
  return BOOLEAN;
}

// The left side starts after "before". A constant result stays adaptable.
static Type binary(Type left, const Expr *node, Instruction *before, int *constant) {
  Literal first = { *constant, before, region->last };
  *constant = 0;
  if (node->operator == AND || node->operator == OR) return logical(left, node);
  Type right = expression(node->right);
  Literal second = literal;
  unify(&left, &first, &right, &second);
  reject_parameter(left, "operate with it", node->mark);
  reject_parameter(right, "operate with it", node->mark);
  unsigned i = 0;
  while (operators[i].token != node->operator) i++;
  Operation op = operators[i].op;
  if (op < IR_EQUAL) {
    *constant = first.constant && second.constant;
    return arithmetic(left, right, node->operator, node->mark);
  }
  require_same_number(left, right, operators[i].text, node->mark);
  if (left != right || left >= VOID || (left == BOOLEAN && op != IR_EQUAL && op != IR_DIFFERENT))
    fail_at(node->mark, "C211", "Incompatible comparison operands");
  emit(op, BOOLEAN, node->mark)->operand = left;
  return BOOLEAN;
}

static Type unwrap(Type type, const Expr *node) {
  // An error that leaves a test makes it fail.
  int propagate = node->kind == EXPR_PROPAGATE && (active || !testing);
  if (!is_failure(type)) fail_at(node->mark, "C282", "Expected an Option or Result");
  if (propagate && (!active || !has_kind(active->result, definition(type)->kind) ||
                    payload_type(active->result, FAILURE_TAG) != payload_type(type, FAILURE_TAG)))
    fail_at(node->mark, "C240", "Incompatible propagation target");
  Type success = payload_type(type, SUCCESS_TAG);
  emit(propagate ? IR_PROPAGATE : has_kind(type, OPTION) ? IR_UNWRAP_OPTION : IR_UNWRAP, success, node->mark);
  return success;
}

static int is_position(Name name) {
  return *name.text >= '0' && *name.text <= '9';
}

static const TextMethod *text_method(const char *name) {
  for (unsigned i = 0; i < TEXT_METHODS; i++)
    if (same(name, text_methods[i].name)) return &text_methods[i];
  return NULL;
}

static Type text_member(Name name, Chain *chain) {
  const TextMethod *method = text_method(name.text);
  if (!method) fail_at(name.span, "C256", "Unknown method '%s' of string", name.text);
  if (!method->property) {
    const Expr *arguments = require(chain, EXPR_CALL, name.after, '(');
    for (unsigned i = 0; i < method->count; i++) {
      if (i == arguments->argument_count) fail_at(arguments->close, "C104", "Expected an expression");
      const Expr *argument = arguments->arguments[i];
      if (expected_expression(argument, method->parameters[i]) != method->parameters[i])
        fail_at(argument->after, "C210", "Wrong type for argument %u of '%s'", i + 1, name.text);
    }
    if (arguments->argument_count > method->count)
      fail_at(unexpected_argument(arguments, method->count), "C100", "Expected ')'");
  }
  Type result = method->wrapper == OPTIONAL ? standard_enum(OPTION, method->result, EMPTY, name.after)
              : method->wrapper == LISTED ? list_type(method->result, 0) : method->result;
  emit(IR_TEXT_METHOD, result, name.span)->index = method - text_methods;
  origin = 0;
  return result;
}

static Type list_member(Type type, Name name, Chain *chain) {
  Type element = payload_type(type, 0);
  int array = has_kind(type, ARRAY);
  unsigned index = 0;
  while (index < LIST_METHODS && !same(name.text, list_methods[index].name)) index++;
  if (index == LIST_METHODS)
    fail_at(name.span, "C256", "Unknown method '%s' of %s", name.text, array ? "an array" : "a list");
  const ListMethod *method = &list_methods[index];
  if (array && method->resizes) fail_at(name.span, "C301", "An array cannot change its size. Use a list for '%s'", name.text);
  if (!valid_element(method->rule, element)) {
    static const char *const rules[] = { "", "numbers, bool, char or string", "numbers, char or string", "char or string" };
    fail_at(name.span, "C302", "'%s' needs elements of type %s", name.text, rules[method->rule]);
  }
  unsigned count = strlen(method->parameters);
  if (!method->property) {
    const Expr *arguments = require(chain, EXPR_CALL, name.after, '(');
    for (unsigned i = 0; i < count; i++) {
      if (i == arguments->argument_count) fail_at(arguments->close, "C104", "Expected an expression");
      const Expr *argument = arguments->arguments[i];
      char kind = method->parameters[i];
      Type expected = kind == 'i' ? INTEGER : kind == 'e' ? element : kind == 't' ? TEXT : list_type(element, 0);
      Type actual = expected_expression(argument, expected);
      int valid = actual == expected || (kind == 'l' && is_list(actual) && payload_type(actual, 0) == element);
      if (!valid) fail_at(argument->after, "C210", "Wrong type for argument %u of '%s'", i + 1, name.text);
      if (kind != 'i' && kind != 't' && element >= FIRST_ENUM && active) active->stores_reference = 1;
    }
    if (arguments->argument_count > count) fail_at(unexpected_argument(arguments, count), "C100", "Expected ')'");
  }
  Type result;
  switch (method->result) {
    case 'v': result = VOID; break;
    case 'i': result = INTEGER; break;
    case 'b': result = BOOLEAN; break;
    case 't': result = TEXT; break;
    case 's': result = type; break;
    case 'e': result = standard_enum(OPTION, element, EMPTY, name.after); break;
    case 'n': result = standard_enum(OPTION, INTEGER, EMPTY, name.after); break;
    case 'l': result = standard_enum(OPTION, list_type(element, 0), EMPTY, name.after); break;
    default: result = standard_enum(RESULT, VOID, INDEX_ERROR, name.after);
  }
  Instruction *instruction = emit(IR_LIST_METHOD, result, name.span);
  instruction->index = index;
  instruction->operand = layout(element);
  origin = 0;
  return result;
}

static void index_operand(const Expr *node) {
  if (expected_expression(node->right, INTEGER) != INTEGER)
    fail_at(node->right->after, "C303", "Expected an int position");
}

// A literal position in an array is checked now and always has a value.
static int known_position(Type type, const Expr *node) {
  const Expr *position = node->right;
  if (!has_kind(type, ARRAY) || position->kind != EXPR_INTEGER) return 0;
  unsigned length = definition(type)->length;
  if (position->negative || position->number >= length)
    fail_at(position->start, "C304", "This array has the positions 0 to %u", length - 1);
  return 1;
}

static Type index_value(Type type, const Expr *node) {
  if (type == TEXT) fail_at(node->mark, "C303", "Strings have no positions. Use slice or chars()");
  if (!is_list(type)) fail_at(node->mark, "C303", "Expected a list or an array before the position");
  index_operand(node);
  origin = 0;
  Type element = payload_type(type, 0);
  if (known_position(type, node)) {
    emit(IR_INDEX_ARRAY, element, node->mark);
    return element;
  }
  Type result = standard_enum(OPTION, element, EMPTY, node->after);
  emit(IR_INDEX, result, node->mark);
  return result;
}

static Type member(Type type, const Expr *node, Chain *chain) {
  Name name = node->name;
  if (is_position(name) && !is_tuple(type)) fail_at(name.span, "C270", "Expected a tuple before the position");
  if (is_tuple(type) && (!is_position(name) || find_member(type, name.text) < 0))
    fail_at(name.span, "C251", "This tuple has the positions .0 to .%u", definition(type)->count - 1);
  if (is_list(type)) return list_member(type, name, chain);
  if (!is_struct(type) && (type != TEXT || !text_method(name.text)) && find_method(type, name.text).function)
    return method_call(type, 0, node, 1, chain);
  if (type == TEXT) return text_member(name, chain);
  if (has_kind(type, PARAMETER)) {
    if (parameter_bounds(type)->count) return method_call(type, 0, node, 1, chain);
    reject_parameter(type, "use its members", name.span);
  }
  if (is_struct(type)) {
    if (*definition(type)->name &&
        (upcoming(chain, EXPR_CALL) || find_method(layout(type), name.text).function))
      return method_call(type, 0, node, 1, chain);
    unsigned index = member_index(type, name);
    Type field = payload_type(type, index);
    emit(IR_FIELD, field, name.span)->index = index;
    origin = 0;
    return field;
  }
  if (!has_kind(type, OPTION) && type != VOID && !is_failure(type) && upcoming(chain, EXPR_CALL))
    fail_at(name.span, "C256", "Unknown method '%s' of '%s'", name.text, type_text(type));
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
  Instruction *before = region->last;
  Type type = primary(chain.nodes[0], &chain);
  ExprKind first = chain.nodes[0]->kind;
  int constant = first == EXPR_INTEGER || first == EXPR_FLOAT || (first == EXPR_UNARY && literal.constant);
  while (chain.next < chain.count) {
    const Expr *node = chain.nodes[chain.next++];
    unsigned source = origin;
    if (node->kind != EXPR_BINARY) constant = 0;
    switch (node->kind) {
      case EXPR_MEMBER:
        type = member(type, node, &chain);
        break;
      case EXPR_INDEX:
        type = index_value(type, node);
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
        type = binary(type, node, before, &constant);
        origin = source;
        break;
      default:
        fail_at(node->mark, "C284", "Only stdin.read_line() supports '.await'");
    }
  }
  literal = (Literal){ constant, before, region->last };
  return type;
}

static Type transfer(const Statement *node, Type expected, unsigned *source) {
  if (!node->moved.text) return expression_value(node->value, expected, source);
  Name name = node->moved;
  size_t slot = find_local(name.text);
  if (slot == local_count) {
    if (find_global(name.text)) fail_at(name.span, "C278", "Cannot move the global variable '%s'", name.text);
    fail_at(name.span, "C001", "Unknown variable '%s'", name.text);
  }
  Local *owner = &locals[slot];
  if (owner->module != module) fail_at(name.span, "C278", "Cannot move '%s' because it is imported", name.text);
  require_live(owner, name.span);
  if (!is_struct(owner->type)) fail_at(name.span, "C277", "Expected a struct variable after 'move'");
  if (!owner->group || groups[owner->group].escaped)
    fail_at(name.span, "C278", "Cannot prove exclusive ownership of '%s'", name.text);
  if (groups[owner->group].loop < loop_depth)
    fail_at(name.span, "C279", "Cannot move '%s' from an outer loop scope", name.text);
  for (size_t i = 0; i < move_floor; i++)
    if (locals[i].group == owner->group)
      fail_at(name.span, "C280", "Cannot move '%s' across a pending expression", name.text);
  const Ownership *group = &groups[owner->group];
  if (group->producer) defer(NEEDS_FRESH, name.span, name.text, group->producer, 0);
  for (size_t i = 0; i < group->loans.count; i++)
    defer(NEEDS_LOAN, name.span, name.text, functions[group->loans.items[i]], 0);
  if (group->holder_count) defer(NEEDS_HOLDERS, name.span, name.text, NULL, owner->group);
  // Any later use of an old alias proves that its lifetime overlaps this
  // transfer. This includes readonly aliases and stored bound methods.
  unsigned moved = owner->group;
  for (size_t i = 0; i < local_count; i++)
    if (locals[i].group == moved) locals[i].invalid = i == slot ? MOVED : LIVE_ALIAS;
  emit(IR_MOVE, owner->type, name.span)->index = slot;
  *source = new_group(NULL);
  return as_expected(owner->type, expected, name.after);
}

static Span value_end(const Statement *node) {
  return node->moved.text ? node->moved.after : node->value->after;
}

static void own(unsigned group, Variable *holder) {
  if (!group) return;
  Ownership *owner = &groups[group];
  if (!owner->owned) owner->loop = loop_depth;
  owner->owned = 1;
  if (holder) APPEND(owner->holders, owner->holder_count, owner->holder_capacity, holder);
}

// Store the top operand in a new variable.
static void define(const Statement *node, Name name, Type type, unsigned group) {
  Local local = binding(name);
  if (node->constant) local.fixed = "it is a constant";
  if (node->kind == STATEMENT_EACH) local.fixed = "it is a loop variable";
  local.type = type;
  local.group = group;
  Instruction *instruction = emit(IR_SET, type, name.span);
  if (!active && !block_level) {
    Variable *variable = local.variable = allocate(sizeof *variable);
    *variable = (Variable){ .name = local.name, .global = { .type = type }, .order = variable_count,
                            .position = item_position, .module = module,
                            .constant = node->constant, .exported = node->exported };
    APPEND(variables, variable_count, variable_capacity, variable);
    instruction->global = &variable->global;
  }
  own(group, local.variable);
  instruction->index = add_local(local);
}

// Read each value from a hidden variable that holds the tuple.
static void unpack(const Statement *node, Type type) {
  if (!is_tuple(type) || definition(type)->count != node->name_count)
    fail_at(value_end(node), "C297", "Expected a tuple with %zu values", node->name_count);
  Instruction *instruction = emit(IR_SET, type, node->start);
  instruction->index = add_local((Local){ .name = "", .type = type });
  for (unsigned i = 0; i < node->name_count; i++) {
    Name name = node->names[i];
    if (same(name.text, "_")) continue;
    for (unsigned j = 0; j < i; j++)
      if (same(name.text, node->names[j].text)) fail_at(name.span, "C206", "Duplicate variable '%s'", name.text);
    Type part = payload_type(type, i);
    emit(IR_GET, type, name.span)->index = instruction->index;
    emit(IR_FIELD, part, name.span)->index = i;
    define(node, name, part, 0);
  }
}

static void declaration(const Statement *node) {
  if (!node->name_count) binding(node->name);
  Type declared = node->type ? value_annotation(node->type) : EMPTY;
  unsigned group;
  Type type = transfer(node, declared, &group);
  if (declared && type != declared) fail_at(value_end(node), "C241", "Wrong initializer type");
  if (type == VOID) fail_at(node->value->start, "C292", "void has no value to store");
  if (!node->name_count) {
    define(node, node->name, type, group);
    return;
  }
  escape(group);
  unpack(node, type);
}

static void assign_field(const Statement *node) {
  const Expr *target = node->target;
  Type owner = expected_expression(target->left, EMPTY);
  Name name = target->name;
  if (!is_struct(owner)) fail_at(name.span, "C270", "Expected a struct before the field");
  if (is_tuple(owner)) fail_at(name.span, "C271", "The values of a tuple cannot change");
  if (is_position(name)) fail_at(name.span, "C270", "Expected a tuple before the position");
  unsigned index = member_index(owner, name);
  Definition *view = definition(owner);
  Variant *field = &view->members[index];
  if (view->tracking_receiver) active->writes[index] = 1;
  if (field->readonly || (view->frozen && view->frozen[index]))
    fail_at(name.span, "C271", "Cannot assign to readonly field '%s'", field->name);
  Type value;
  if (node->operator) {
    const Expr *root = target->left;
    while (root->kind == EXPR_MEMBER) root = root->left;
    if (root->kind == EXPR_NAME) {
      // Reading variables and fields twice is safe, and keeps the struct
      // eligible for local storage.
      expression(target);
    } else {
      // A position can call functions, so evaluate the path once.
      emit(IR_DUPLICATE, owner, name.span);
      emit(IR_FIELD, field->payload, name.span)->index = index;
    }
    value = arithmetic(field->payload, expected_expression(node->value, field->payload), node->operator, node->mark);
  } else {
    unsigned source;
    value = transfer(node, field->payload, &source);
    escape(source);
  }
  if (value != field->payload) fail_at(value_end(node), "C253", "Wrong type for field '%s'", field->name);
  if (active && value >= FIRST_ENUM) active->stores_reference = 1;
  emit(IR_SET_FIELD, EMPTY, name.span)->index = index;
}

static void assign_variable(const Statement *node) {
  Name name = node->target->name;
  size_t slot = find_local(name.text);
  Variable *variable = slot < local_count ? NULL : find_global(name.text);
  if (slot == local_count && !variable) fail_at(name.span, "C001", "Unknown variable '%s'", name.text);
  const char *fixed = variable ? variable->constant ? "it is a constant" : NULL : locals[slot].fixed;
  if ((variable ? variable->module : locals[slot].module) != module) fixed = "it is imported";
  if (fixed) fail_at(name.span, "C289", "Cannot reassign '%s' because %s", name.text, fixed);
  Type type = variable ? variable->global.type : locals[slot].type;
  // An arm or a loop body may run any number of times, including none.
  int uncertain = !variable && (slot < move_floor || locals[slot].loop < loop_depth);
  if (uncertain) require_live(&locals[slot], name.span);
  Type value;
  unsigned source = 0;
  if (node->operator) {
    expression(node->target);
    value = arithmetic(type, expected_expression(node->value, type), node->operator, node->mark);
  } else {
    value = transfer(node, type, &source);
  }
  if (value != type) fail_at(value_end(node), "C288", "Wrong type for variable '%s'", name.text);
  Instruction *instruction = emit(IR_ASSIGN, type, name.span);
  if (variable) {
    use_global(variable);
    if (type >= FIRST_ENUM) active->stores_reference = 1;
    escape(source);
    instruction->global = &variable->global;
    return;
  }
  Local *local = &locals[slot];
  instruction->index = slot;
  if (local->variable) instruction->global = &local->variable->global;
  own(source, local->variable);
  if (uncertain) {
    escape(local->group);
    escape(source);
    source = 0;
  }
  local->group = source;
  local->invalid = 0;
}

static void assign_index(const Statement *node) {
  const Expr *target = node->target;
  Type owner = expected_expression(target->left, EMPTY);
  if (!is_list(owner)) fail_at(target->mark, "C303", "Expected a list or an array before the position");
  index_operand(target);
  known_position(owner, target);
  Type element = payload_type(owner, 0), value;
  if (node->operator) {
    emit(IR_INDEX_KEEP, element, target->mark);
    value = arithmetic(element, expected_expression(node->value, element), node->operator, node->mark);
  } else {
    unsigned source;
    value = transfer(node, element, &source);
    escape(source);
  }
  if (value != element) fail_at(value_end(node), "C305", "Wrong type for this element");
  if (active && value >= FIRST_ENUM) active->stores_reference = 1;
  emit(IR_SET_INDEX, EMPTY, target->mark);
}

static void assignment(const Statement *node) {
  const Expr *root = node->target;
  while (root->kind == EXPR_MEMBER || root->kind == EXPR_INDEX || root->kind == EXPR_UNWRAP) root = root->left;
  if (root->kind != EXPR_NAME || node->target->kind == EXPR_UNWRAP) fail_at(node->mark, "C294", "Cannot assign to this expression");
  if (node->target->kind == EXPR_MEMBER) assign_field(node);
  else if (node->target->kind == EXPR_INDEX) assign_index(node);
  else assign_variable(node);
}

// Joins the lines that explain a failed assert.
typedef struct {
  unsigned count, values;
  const char *names[8];
} Detail;

// Adds the value that a slot or an expression gives, with quotes around a
// string. Adds nothing if it has no text.
static int show(Detail *detail, const char *label, Type type, unsigned slot, const Expr *value, Span span) {
  Region saved = *region;
  if (detail->values) {
    size_t size = strlen(label) + 2;
    char *line = allocate(size);
    snprintf(line, size, "\n%s", label);
    label = line;
  }
  emit(IR_TEXT, TEXT, span)->text = label;
  Instruction *quote = emit(IR_TEXT, TEXT, span);
  if (value) type = expression(value);
  else emit(IR_GET, type, span)->index = slot;
  if (!type || type >= VOID) {
    // Forget the instructions that read it.
    *region = saved;
    if (saved.last) saved.last->next = NULL;
    return 0;
  }
  quote->text = type == TEXT ? "\"" : type == CHAR ? "'" : "";
  format_number(type, span);
  if (type == TEXT) {
    // Keep the value in one line.
    emit(IR_TEXT, TEXT, span)->text = "\n";
    emit(IR_TEXT, TEXT, span)->text = "\\n";
    emit(IR_TEXT_METHOD, TEXT, span)->index = TEXT_REPLACE;
  }
  emit(IR_TEXT, TEXT, span)->text = quote->text;
  detail->count += 4;
  detail->values++;
  return 1;
}

// Text of a variable or of its fields, or NULL for other expressions.
static const char *path_text(const Expr *node) {
  if (node->type) return NULL;
  if (node->kind == EXPR_NAME) {
    const char *name = node->name.text;
    if (find_local(name) < local_count) return name;
    return find_global(name) ? name : NULL;
  }
  const char *left = node->kind == EXPR_MEMBER ? path_text(node->left) : NULL;
  if (!left) return NULL;
  size_t size = strlen(left) + strlen(node->name.text) + 2;
  char *text = allocate(size);
  snprintf(text, size, "%s.%s", left, node->name.text);
  return text;
}

// Reading a variable again has no effects, so a failure can show the ones
// in the condition.
static void show_variables(Detail *detail, const Expr *node) {
  if (!node || detail->values == sizeof detail->names / sizeof *detail->names) return;
  const char *name = path_text(node);
  if (name) {
    for (unsigned i = 0; i < detail->values; i++)
      if (same(detail->names[i], name)) return;
    size_t size = strlen(name) + 5;
    char *label = allocate(size);
    snprintf(label, size, "  %s: ", name);
    unsigned index = detail->values;
    if (show(detail, label, EMPTY, 0, node, node->start)) detail->names[index] = name;
    return;
  }
  // A called name is a function or a method, not a value.
  const Expr *left = node->left;
  if (node->kind == EXPR_CALL && left) left = left->kind == EXPR_MEMBER ? left->left : NULL;
  if (node->kind == EXPR_MATCH || node->kind == EXPR_CATCH) return;
  show_variables(detail, left);
  show_variables(detail, node->right);
  for (size_t i = 0; i < node->argument_count; i++) show_variables(detail, node->arguments[i]);
}

// Starts the code for a false condition, which ends in end_failure.
static Region *begin_failure(const Expr *message, Span span) {
  emit(IR_NOT, BOOLEAN, span);
  Region *outer = enter(&emit(IR_IF, EMPTY, span)->body);
  if (!message) emit(IR_TEXT, TEXT, span)->text = "";
  else if (expected_expression(message, EMPTY) != TEXT) fail_at(message->after, "C241", "Expected a string message");
  return outer;
}

static void end_failure(const Detail *detail, Region *outer, Span span) {
  if (detail->count) emit(IR_CONCAT, TEXT, span)->index = detail->count;
  else emit(IR_TEXT, TEXT, span)->text = "";
  emit(IR_ASSERT, EMPTY, span);
  region = outer;
}

static unsigned keep(Type type, Span span) {
  unsigned slot = add_local((Local){ .name = "", .type = type });
  emit(IR_SET, type, span)->index = slot;
  return slot;
}

static Instruction *read_slot(Type type, unsigned slot, Span span) {
  Instruction *instruction = emit(IR_GET, type, span);
  instruction->index = slot;
  return instruction;
}

static void assert_condition(const Expr *condition, const Expr *message, Span span) {
  if (condition->kind == EXPR_BINARY && condition->operator == AND) {
    // Each side fails on its own, so the error points to the false one.
    assert_condition(condition->left, message, condition->left->start);
    assert_condition(condition->right, message, condition->right->start);
    return;
  }
  if (expected_expression(condition, EMPTY) != BOOLEAN) fail_at(condition->after, "C216", "Expected a bool condition");
  Instruction *last = region->last;
  Detail detail = {0};
  if (condition->kind == EXPR_BINARY && last->op >= IR_EQUAL && last->op <= IR_GREATER_EQUAL) {
    // Turn the comparison into the store of its right side.
    Operation op = last->op;
    Type type = last->operand;
    unsigned right = add_local((Local){ .name = "", .type = type });
    last->op = IR_SET;
    last->type = type;
    last->operand = EMPTY;
    last->index = right;
    unsigned left = keep(type, span);
    read_slot(type, left, span);
    read_slot(type, right, span);
    emit(op, BOOLEAN, condition->mark)->operand = type;
    Region *outer = begin_failure(message, span);
    show(&detail, "  left:  ", type, left, NULL, span);
    show(&detail, "  right: ", type, right, NULL, span);
    end_failure(&detail, outer, span);
    return;
  }
  Region *outer = begin_failure(message, span);
  const Expr *inner = condition->kind == EXPR_UNARY ? condition->right : condition;
  if (!path_text(inner)) show_variables(&detail, inner);
  end_failure(&detail, outer, span);
}

// Works in the type of the first number, and turns an int literal into a float.
static Type float_argument(const Expr *node, Type expected) {
  Type type = expected_expression(node, expected);
  if (!expected && !is_float(type)) type = adapt(type, &literal, F64);
  if (!is_float(type) || (expected && type != expected)) fail_at(node->start, "C210", "assert.close expects floats of one type");
  return type;
}

// Both differences must be small, which is never true with NaN.
static void assert_close(const Expr *node, Span span) {
  if (node->argument_count != 3) fail_at(node->close, "C100", "Write assert.close(value, expected, margin)");
  Type type = float_argument(node->arguments[0], EMPTY);
  unsigned left = keep(type, span);
  float_argument(node->arguments[1], type);
  unsigned right = keep(type, span);
  float_argument(node->arguments[2], type);
  unsigned margin = keep(type, span);
  Region *outer = region;
  for (int i = 0; i < 2; i++) {
    read_slot(type, i ? right : left, span);
    read_slot(type, i ? left : right, span);
    emit(IR_SUBTRACT, type, span);
    read_slot(type, margin, span);
    emit(IR_LESS_EQUAL, BOOLEAN, span)->operand = type;
    if (!i) enter(&emit(IR_AND, BOOLEAN, span)->body);
  }
  region = outer;
  Detail detail = {0};
  outer = begin_failure(NULL, span);
  show(&detail, "  value:    ", type, left, NULL, span);
  show(&detail, "  expected: ", type, right, NULL, span);
  show(&detail, "  margin:   ", type, margin, NULL, span);
  end_failure(&detail, outer, span);
}

static void expected_text(const Expr *node, size_t index, Span span) {
  if (node->argument_count > index + 1) fail_at(unexpected_argument(node, index + 1), "C100", "Expected ')'");
  if (node->argument_count == index) emit(IR_TEXT, TEXT, span)->text = "";
  else if (expected_expression(node->arguments[index], EMPTY) != TEXT)
    fail_at(node->arguments[index]->start, "C241", "Expected the text of the error");
}

// Unwraps the value where it can stop.
static void assert_fails(const Expr *node, Span span) {
  if (!node->argument_count) fail_at(node->close, "C104", "Expected an expression");
  const Expr *value = node->arguments[0];
  Type type = expected_expression(value, EMPTY);
  if (!is_failure(type)) fail_at(value->start, "C282", "Expected an Option or Result");
  unsigned slot = keep(type, span);
  expected_text(node, 1, span);
  Instruction *block = emit(IR_STOPS, EMPTY, span);
  block->index = EXPECT_ERROR;
  Region *outer = enter(&block->body);
  read_slot(type, slot, span);
  emit(has_kind(type, OPTION) ? IR_UNWRAP_OPTION : IR_UNWRAP, payload_type(type, SUCCESS_TAG), span);
  emit(IR_DROP, EMPTY, span);
  region = outer;
}

// "assert" is a normal name if the program declares it.
static int is_assert(const Expr *node) {
  unsigned index;
  return node->kind == EXPR_NAME && same(node->name.text, "assert") && !node->type && find_local("assert") == local_count &&
         !find_global("assert") && !find_function(EMPTY, "assert", &index) && !find_import("assert");
}

// assert(condition), assert(condition, message), assert.close and assert.fails.
static int assertion(const Expr *node) {
  if (node->kind != EXPR_CALL) return 0;
  Span span = node->start;
  if (node->left->kind == EXPR_MEMBER && is_assert(node->left->left)) {
    Name name = node->left->name;
    if (same(name.text, "close")) assert_close(node, span);
    else if (same(name.text, "fails")) assert_fails(node, span);
    else if (same(name.text, "stops") || same(name.text, "prints"))
      fail_at(name.span, "C327", "Write the code to check in braces after assert.%s(...)", name.text);
    else fail_at(name.span, "C327", "Unknown 'assert.%s'. Use close, fails, stops or prints", name.text);
    return 1;
  }
  if (!is_assert(node->left)) return 0;
  if (!node->argument_count) fail_at(node->close, "C104", "Expected an expression");
  if (node->argument_count > 2) fail_at(unexpected_argument(node, 2), "C100", "Expected ')'");
  assert_condition(node->arguments[0], node->argument_count == 2 ? node->arguments[1] : NULL, span);
  return 1;
}

static int discard_value(const Expr *node) {
  if (assertion(node)) return FALLTHROUGH;
  if (node->kind == EXPR_MATCH) {
    int exits;
    match_value(node, 1, &exits);
    return exits;
  }
  if (node->kind < EXPR_CALL || node->kind == EXPR_BINARY)
    fail_at(node->start, "C286", "This expression has no effect");
  Type type = expected_expression(node, EMPTY);
  if (has_kind(type, RESULT)) fail_at(node->after, "C285", "Handle this Result with '?', '!' or catch");
  emit(IR_DROP, EMPTY, node->start);
  return FALLTHROUGH;
}

static Instruction *pattern_test(const Pattern *pattern, const Expr *subject, const Variant **variant) {
  Name name = pattern->qualifier.text ? pattern->qualifier : pattern->variant;
  Type type = EMPTY;
  Kind kind = ENUM;
  Generic *generic = NULL;
  unsigned tag;
  if (pattern->qualifier.text) {
    generic = find_generic(name.text);
    type = generic ? generic->self : named_type(name);
    if (type < FIRST_ENUM) fail_at(name.span, "C215", "Expected an enum variant");
    if (!is_enum(type)) fail_at(name.span, "C245", "Expected an enum");
    tag = member_index(type, pattern->variant);
  } else {
    int option = same(name.text, "Some") || same(name.text, "None");
    if (!option && !same(name.text, "Ok") && !same(name.text, "Err"))
      fail_at(name.span, "C215", "Expected an enum variant");
    kind = option ? OPTION : RESULT;
    tag = same(name.text, "None") || same(name.text, "Err");
  }
  Type actual = expression(subject);
  if (kind != ENUM) {
    if (!has_kind(actual, kind))
      fail_at(subject->after, "C215", "Expected %s", kind == OPTION ? "Option" : "Result");
  } else if (generic ? !is_enum(actual) || definition(actual)->generic != generic : actual != type) {
    fail_at(subject->after, "C237", "Pattern expects '%s'", definition(type)->name);
  }
  *variant = &definition(actual)->members[tag];
  if (!(*variant)->payload && pattern->binding_count)
    fail_at(pattern->open, "C235", "This variant takes no value");
  Instruction *instruction = emit(IR_IF_VARIANT, (*variant)->payload, pattern->start);
  instruction->number = tag;
  return instruction;
}

static void test_event(TestEvent event, Span span) {
  emit(IR_EVENT, EMPTY, span)->index = event;
}

static void test_code(const Statement *node) {
  unsigned floor = loop_floor;
  loop_floor = loop_depth;
  test_event(TEST_STARTED, node->start);
  if (block(&node->body) & FALLTHROUGH) test_event(TEST_PASSED, node->start);
  loop_floor = floor;
}

// The runner starts the program again for each case.
static void test_case(const Statement *node) {
  const Expr *title = node->test->title;
  emit(IR_CASE, BOOLEAN, node->start);
  Region *outer = enter(&emit(IR_IF, EMPTY, node->start)->body);
  expected_expression(title, TEXT);
  emit(IR_TITLE, EMPTY, title->start);
  test_code(node);
  region = outer;
}

// The program ends with the selected test, so the code after it never sees
// what its body moved.
static void test_body(const Statement *node) {
  const TestNode *test = node->test;
  int saved = testing;
  testing = 1;
  if (test->kind == TEST_GROUP) {
    test_depth++;
    block(&node->body);
    test_depth--;
  } else {
    if (test->condition) {
      if (expected_expression(test->condition, EMPTY) != BOOLEAN)
        fail_at(test->condition->after, "C216", "Expected a bool condition");
      Region *outer = enter(&emit(IR_IF, EMPTY, node->start)->body);
      test_event(TEST_SKIPPED, node->start);
      region = outer;
    }
    if (test->cases) {
      block_level++;
      repetition(test->cases);
      block_level--;
      test_event(TEST_NO_CASE, node->start);
    } else {
      test_code(node);
    }
  }
  testing = saved;
}

static unsigned add_test(const TestNode *node) {
  Test test = { .kind = node->kind, .depth = test_depth, .has_cases = node->cases != NULL,
                .name = (char *)node->name, .reason = (char *)node->reason, .stops = (char *)node->stops, .timeout = node->timeout };
  APPEND(tests, test_count, test_capacity, test);
  return test_count - 1;
}

// The block of assert.stops can end at any point, so it counts as a branch.
static int expectation(const Statement *node) {
  const Expr *call = node->value;
  const Expr *member = call->kind == EXPR_CALL ? call->left : NULL;
  if (!member || member->kind != EXPR_MEMBER || !is_assert(member->left)) fail_at(node->start, "C100", "Expected ';'");
  Name name = member->name;
  int stops = same(name.text, "stops");
  if (!stops && !same(name.text, "prints"))
    fail_at(name.span, "C327", "Only assert.stops and assert.prints have a block");
  if (active || !testing) fail_at(node->start, "C327", "Use assert.%s inside a test", name.text);
  if (!stops && !call->argument_count) fail_at(call->close, "C104", "Expected the printed text");
  expected_text(call, 0, node->start);
  unsigned expected = stops ? 0 : keep(TEXT, node->start);
  unsigned floor = loop_floor;
  loop_floor = loop_depth;
  conditional(node);
  loop_floor = floor;
  if (stops) return FALLTHROUGH;
  unsigned printed = keep(TEXT, node->start);
  read_slot(TEXT, printed, node->start);
  read_slot(TEXT, expected, node->start);
  emit(IR_EQUAL, BOOLEAN, node->start)->operand = TEXT;
  Detail detail = {0};
  Region *outer = begin_failure(NULL, node->start);
  show(&detail, "  printed:  ", TEXT, printed, NULL, node->start);
  show(&detail, "  expected: ", TEXT, expected, NULL, node->start);
  end_failure(&detail, outer, node->start);
  return FALLTHROUGH;
}

static int conditional(const Statement *node) {
  size_t saved = local_count;
  Instruction *instruction, *selected = NULL;
  const Variant *variant = NULL;
  if (node->pattern) {
    instruction = pattern_test(node->pattern, node->value, &variant);
  } else if (node->kind == STATEMENT_EXPECT) {
    int stops = same(node->value->left->name.text, "stops");
    instruction = emit(stops ? IR_STOPS : IR_PRINTS, stops ? EMPTY : TEXT, node->start);
    instruction->index = EXPECT_STOP;
  } else if (node->test) {
    unsigned index = add_test(node->test);
    if (node->test->kind == TEST_TODO) return FALLTHROUGH;
    selected = emit(IR_SELECTED, BOOLEAN, node->start);
    selected->index = index;
    instruction = emit(IR_IF, EMPTY, node->start);
  } else {
    if (expression(node->value) != BOOLEAN) fail_at(node->value->after, "C216", "Expected a bool condition");
    instruction = emit(IR_IF, EMPTY, node->start);
  }
  // Both branches start with the same permissions. Only paths reaching
  // the join can invalidate later reads or expose an alias.
  typedef struct { unsigned group; unsigned char invalid, escaped; } State;
  State *before = allocate(saved * sizeof(State));
  State *after_yes = allocate(saved * sizeof(State));
  for (size_t i = 0; i < saved; i++)
    before[i] = (State){ locals[i].group, locals[i].invalid, groups[locals[i].group].escaped };
  Region *outer = enter(&instruction->body);
  if (variant && variant->payload) {
    instruction->index = bind_payload(node->pattern, variant);
    unpack_payload(node->pattern, variant, instruction->index);
  }
  int left = 0;
  if (selected) {
    test_body(node);
    selected->count = test_count;
  } else {
    left = block(&node->body);
  }
  for (size_t i = 0; i < saved; i++) {
    after_yes[i] = (State){ locals[i].group, locals[i].invalid, groups[before[i].group].escaped };
    locals[i].invalid = before[i].invalid;
    locals[i].group = before[i].group;
  }
  for (size_t i = 0; i < saved; i++) groups[before[i].group].escaped = before[i].escaped;
  local_count = saved;
  region = &instruction->otherwise;
  int right = block(&node->otherwise);
  region = outer;
  for (size_t i = 0; i < saved; i++) {
    Ownership *group = &groups[before[i].group];
    if (!(right & FALLTHROUGH)) locals[i].invalid = before[i].invalid;
    if ((left & FALLTHROUGH) && after_yes[i].invalid) locals[i].invalid = after_yes[i].invalid;
    // A loop jump can carry an escaped reference past this join.
    if (!(right & (FALLTHROUGH | BROKEN | CONTINUED))) group->escaped = before[i].escaped;
    if (left & (FALLTHROUGH | BROKEN | CONTINUED)) group->escaped |= after_yes[i].escaped;
  }
  // A variable reassigned on one side can hold either record afterwards.
  for (size_t i = 0; i < saved; i++) {
    if (!(left & FALLTHROUGH) || locals[i].group == after_yes[i].group) continue;
    if (right & FALLTHROUGH) {
      escape(locals[i].group);
      escape(after_yes[i].group);
      locals[i].group = 0;
    } else {
      locals[i].group = after_yes[i].group;
    }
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
    Local index = fixed_binding(node->index, "it is a loop index");
    Type start = expression(node->value);
    Literal first = literal;
    Type end = expression(node->end);
    unify(&start, &first, &end, &literal);
    if (!is_integer(start)) fail_at(node->value->after, "C223", "Expected an integer range start");
    if (!is_integer(end)) fail_at(node->end->after, "C224", "Expected an integer range end");
    require_same_number(start, end, node->inclusive ? "..=" : "..", node->value->after);
    index.type = start;
    instruction = emit(IR_RANGE, EMPTY, node->start);
    instruction->operand = start;
    instruction->flag = node->inclusive;
    instruction->index = add_local(index);
  } else if (node->kind == STATEMENT_EACH) {
    Type source = expected_expression(node->value, EMPTY);
    if (!is_list(source))
      fail_at(node->value->after, "C108", source == TEXT ? "Use chars() or bytes() to visit a string"
                                                         : "Expected a range, a list or an array");
    Local value = node->name_count ? (Local){ .name = "" } : fixed_binding(node->index, "it is a loop variable");
    value.type = payload_type(source, 0);
    Instruction *last = region->last;
    if (last->op == IR_TEXT_METHOD && (last->index == TEXT_CHARS || last->index == TEXT_BYTES)) {
      // Read the text directly instead of building its list.
      instruction = last;
      instruction->op = IR_EACH;
      instruction->type = EMPTY;
      instruction->operand = value.type;
    } else {
      instruction = emit(IR_EACH_ITEM, EMPTY, node->start);
    }
    instruction->index = add_local(value);
  } else {
    instruction = emit(IR_LOOP, EMPTY, node->start);
  }
  Region *outer = enter(&instruction->body);
  if (node->kind == STATEMENT_WHILE) {
    if (expression(node->value) != BOOLEAN) fail_at(node->value->after, "C216", "Expected a bool condition");
    emit(IR_TEST, EMPTY, node->value->start);
  }
  loop_depth++;
  int exits = FALLTHROUGH;
  block_level++;
  if (node->name_count) {
    Type type = locals[instruction->index].type;
    emit(IR_GET, type, node->start)->index = instruction->index;
    unpack(node, type);
  }
  if (node->tested) test_case(node->tested);
  else exits = block(&node->body);
  block_level--;
  loop_depth--;
  region = outer;
  local_count = saved;
  int result = exits & RETURNED;
  if (node->kind != STATEMENT_LOOP || loop->has_break) result |= FALLTHROUGH;
  return result;
}

static int loop_exit(const Statement *node) {
  int stop = node->kind == STATEMENT_BREAK;
  if (loop_depth == loop_floor) fail_at(node->start, "C225", "'%s' outside a loop", stop ? "break" : "continue");
  unsigned distance = 0;
  if (node->name.text) {
    distance = label_distance(node->name.text);
    if (distance == loop_depth) fail_at(node->name.span, "C227", "Unknown loop label '%s'", node->name.text);
  }
  if (stop) loops[loop_depth - distance - 1].has_break = 1;
  emit(stop ? IR_BREAK : IR_CONTINUE, EMPTY, node->start)->index = distance;
  return stop ? BROKEN : CONTINUED;
}

static unsigned function_index(const Function *fn) {
  unsigned index = 0;
  while (functions[index] != fn) index++;
  return index;
}

static int function_exit(const Statement *node) {
  int failure = node->kind == STATEMENT_FAIL;
  if (failure && (!active || !active->fallible))
    fail_at(node->start, "C242", "Use fail inside a function declared with '-> T ! E'");
  if (!active) fail_at(node->start, "C217", "Return outside a function");
  unsigned tag = failure ? FAILURE_TAG : SUCCESS_TAG;
  Type expected = active->fallible ? payload_type(active->result, tag) : active->result;
  if (!node->value && !node->moved.text) {
    if (expected != VOID) fail_at(node->start, "C218", "Expected a return value");
    emit(IR_UNIT, VOID, node->start);
  } else {
    unsigned source;
    Type actual = transfer(node, expected, &source);
    if (!source || groups[source].owned) active->fresh_result = 0;
    else if (groups[source].producer) add(&active->fresh_calls, function_index(groups[source].producer));
    escape(source);
    if (actual != expected) {
      if (failure) fail_at(value_end(node), "C243", "Wrong failure type");
      fail_at(value_end(node), "C218", "Wrong return type");
    }
  }
  if (active->fallible) construct(active->result, tag, node->start);
  emit(IR_RETURN, EMPTY, node->start);
  return RETURNED;
}

static int statement(const Statement *node) {
  switch (node->kind) {
    case STATEMENT_IF: case STATEMENT_TEST: return conditional(node);
    case STATEMENT_EXPECT: return expectation(node);
    case STATEMENT_LOOP: case STATEMENT_WHILE: case STATEMENT_EACH: case STATEMENT_RANGE: return repetition(node);
    case STATEMENT_BREAK: case STATEMENT_CONTINUE: return loop_exit(node);
    case STATEMENT_RETURN: case STATEMENT_FAIL: return function_exit(node);
    case STATEMENT_LET: declaration(node); break;
    case STATEMENT_ASSIGN: assignment(node); break;
    case STATEMENT_EXPRESSION: return discard_value(node->value);
  }
  return FALLTHROUGH;
}

static int block(const Block *node) {
  size_t saved = local_count;
  int exits = FALLTHROUGH;
  block_level++;
  for (size_t i = 0; i < node->count; i++) {
    if (!(exits & FALLTHROUGH)) fail_at(node->statements[i]->start, "C214", "Unreachable statement");
    exits = (exits & ~FALLTHROUGH) | statement(node->statements[i]);
  }
  block_level--;
  local_count = saved;
  return exits;
}

static const char *native_name(const Function *fn) {
  const char *library = tree->scripts[fn->module]->library;
  if (!library) fail_at(fn->node->name.span, "C313", "Only std modules can declare native functions");
  char *name = allocate(strlen(library) + strlen(fn->name) + 2);
  sprintf(name, "%s.%s", library, fn->name);
  return name;
}

static void check_native(const Function *fn) {
  const char *name = native_name(fn);
  const Native *native = find_native(name, strlen(name));
  int valid = native && !fn->fallible && native->result == fn->result && native_count(native) == fn->count;
  for (size_t i = 0; valid && i < fn->count; i++) valid = native->parameters[i] == fn->parameters[i];
  if (!valid) fail_at(fn->node->name.span, "C314", "'%s' does not match its C function", name);
}

static void declare_function(const FunctionNode *node, Type owner, size_t position, Scope parameters, Function *origin) {
  Name name = node->name;
  if (!owner) reject_imported(name);
  if (!origin && find_function(owner, name.text, NULL)) fail_at(name.span, "C220", "Duplicate function '%s'", name.text);
  if (owner && find_member(owner, name.text) >= 0)
    fail_at(name.span, "C257", "Method '%s' conflicts with a %s", name.text, is_enum(owner) ? "variant" : "field");
  Function *outer = active;
  Scope outer_scope = scope;
  scope = parameters;
  Function *fn = active = allocate(sizeof *fn);
  *fn = (Function){ .name = name.text, .node = node, .module = module, .position = position, .owner = owner,
                    .restricted = node->is_private, .receiver = owner && !node->is_static };
  fn->origin = origin ? origin : fn;
  fn->scope = parameters;
  for (unsigned i = 0; i < parameters.count; i++) fn->abstract |= is_abstract(parameters.types[i]);
  // Nobody knows what the method of an unknown type does.
  fn->uses_shared = fn->stores_reference = node->is_required;
  unsigned fields = is_struct(owner) ? definition(owner)->count : 0;
  fn->writes = allocate(fields);
  int has_this = node->parameter_count && same(node->parameters[0].name.text, "this");
  if (fn->receiver && !has_this)
    fail_at(node->first, "C264", "Expected 'this' first in '%s' or declare 'static fn'", name.text);
  if (owner && node->is_static && has_this)
    fail_at(node->first, "C265", "A static function cannot receive 'this'");
  fn->parameters = allocate(node->parameter_count * sizeof(Type));
  for (size_t i = 0; i < node->parameter_count; i++) {
    const Parameter *parameter = &node->parameters[i];
    if (i == 255) fail_at(parameter->name.span, "C221", "Too many parameters");
    for (size_t j = 0; j < i; j++)
      if (same(parameter->name.text, node->parameters[j].name.text) && !same(parameter->name.text, "this"))
        fail_at(parameter->name.span, "C206", "Duplicate variable '%s'", parameter->name.text);
    if (!i && fn->receiver) {
      // Preserve the origin of inferred aliases while checking the body.
      fn->parameters[i] = is_struct(owner) ? intern_view(owner, allocate(fields), 1) : owner;
    } else {
      binding(parameter->name);
      fn->parameters[i] = value_annotation(parameter->type);
    }
    fn->count++;
  }
  fn->result = annotation(node->result);
  fn->fresh_result = is_struct(fn->result) && !node->is_required;
  fn->fallible = node->error != NULL;
  if (fn->fallible) {
    fn->fresh_result = 0;
    Type error = value_annotation(node->error);
    fn->result = standard_enum(RESULT, fn->result, error, node->error->name.after);
  }
  if (node->is_native) check_native(fn);
  APPEND(functions, function_count, function_capacity, fn);
  active = outer;
  scope = outer_scope;
}

static void check_function(Function *fn) {
  const FunctionNode *node = fn->node;
  // The generic function already covers a version with unknown types.
  if ((fn->abstract && fn->origin != fn) || node->is_required) return;
  active = fn;
  scope = fn->scope;
  module = fn->module;
  local_count = 0;
  for (size_t i = 0; i < fn->count; i++)
    add_local((Local){ .name = node->parameters[i].name.text, .type = fn->parameters[i],
                       .fixed = "it is a parameter" });
  region = &fn->body;
  if (node->is_native) {
    for (size_t i = 0; i < fn->count; i++) emit(IR_GET, fn->parameters[i], node->name.span)->index = i;
    emit(IR_NATIVE, fn->result, node->name.span)->text = native_name(fn);
    emit(IR_RETURN, EMPTY, node->name.span);
  } else if (block(&node->body) & FALLTHROUGH) {
    Type success = fn->fallible ? payload_type(fn->result, SUCCESS_TAG) : fn->result;
    if (success != VOID) fail_at(node->after, "C222", "Missing return in '%s'", fn->name);
    emit(IR_UNIT, VOID, node->after);
    if (fn->fallible) construct(fn->result, SUCCESS_TAG, node->after);
    emit(IR_RETURN, EMPTY, node->after);
  }
  active = NULL;
}

static int combine_calls(Function *fn) {
  int changed = 0;
  for (size_t i = 0; i < fn->calls.count; i++) {
    const Function *callee = functions[fn->calls.items[i]];
    if ((callee->uses_shared && !fn->uses_shared) || (callee->stores_reference && !fn->stores_reference)) {
      fn->uses_shared |= callee->uses_shared;
      fn->stores_reference |= callee->stores_reference;
      changed = 1;
    }
    if (callee->needs && (!fn->needs || fn->needs->order < callee->needs->order)) {
      fn->needs = callee->needs;
      changed = 1;
    }
  }
  for (size_t i = 0; i < fn->receiver_calls.count; i++) {
    const Function *callee = functions[fn->receiver_calls.items[i]];
    for (unsigned j = 0; j < definition(callee->owner)->count; j++) {
      if (!callee->writes[j] || fn->writes[j]) continue;
      fn->writes[j] = changed = 1;
    }
  }
  for (size_t i = 0; i < fn->fresh_calls.count; i++) {
    if (!fn->fresh_result || functions[fn->fresh_calls.items[i]]->fresh_result) continue;
    fn->fresh_result = 0;
    changed = 1;
  }
  return changed;
}

static int satisfied(const Deferred *item) {
  const Function *fn = item->function;
  switch (item->kind) {
    case NEEDS_FRESH: return fn->fresh_result;
    case NEEDS_LOAN: return !fn->uses_shared || !fn->stores_reference;
    case NEEDS_WRITE: return !fn->writes[item->index];
    case NEEDS_GLOBALS: return !fn->needs || fn->needs->order < item->index;
    default: {
      const Ownership *group = &groups[item->index];
      for (size_t i = 0; i < group->holder_count; i++)
        if (group->holders[i]->global.used) return 0;
      return 1;
    }
  }
}

static int precedes(Span a, Span b) {
  return a.file != b.file ? a.file < b.file : a.offset < b.offset;
}

static void check_deferred(void) {
  // Callees usually come first, so few passes are needed.
  int changed = 1;
  while (changed) {
    changed = 0;
    for (size_t i = 0; i < function_count; i++) changed |= combine_calls(functions[i]);
    for (size_t i = function_count; i; i--) changed |= combine_calls(functions[i - 1]);
  }
  const Deferred *first = NULL;
  for (size_t i = 0; i < deferred_count; i++)
    if ((!first || precedes(deferred[i].span, first->span)) && !satisfied(&deferred[i])) first = &deferred[i];
  for (size_t i = 0; i < large_count; i++) {
    const Instruction *number = large_literals[i];
    if (number->op == IR_INTEGER && number->type == INTEGER && (!first || precedes(number->span, first->span)))
      fail_at(number->span, "C003", "Integer out of range");
  }
  if (!first) return;
  if (first->kind == NEEDS_WRITE)
    fail_at(first->span, "C272", "Method '%s' requires write access to '%s'", first->name,
            definition(first->function->owner)->members[first->index].name);
  if (first->kind == NEEDS_GLOBALS)
    fail_at(first->span, "C291", "'%s' uses '%s' before it is initialized", first->name, first->function->needs->name);
  fail_at(first->span, "C278", "Cannot prove exclusive ownership of '%s'", first->name);
}

static void check_builtin(const Item *item, Name name) {
  const char *path = builtin_module(name.text);
  if (!path) fail_at(name.span, "C201", "Unknown import '%s'", name.text);
  if (!same(item->name.text, path)) fail_at(name.span, "C203", "'%s' belongs to '%s'", name.text, path);
}

static int is_exported_twice(const Script *script, const Item *item, size_t index) {
  const char *name = item->locals[index].text;
  for (size_t i = 0; i < script->count; i++) {
    const Item *other = &script->items[i];
    for (size_t j = 0; other->kind == ITEM_IMPORT && other->exported && j < other->name_count; j++)
      if ((other != item || j != index) && same(other->locals[j].text, name)) return 1;
    if (other->exported && other->kind != ITEM_IMPORT && declares(other, name)) return 1;
  }
  return 0;
}

static void import_names(const Script *script, const Item *item) {
  for (size_t i = 0; i < item->name_count; i++) {
    Name name = item->names[i], local = item->locals[i];
    Import import = { .local = local.text, .name = name.text, .module = item->module };
    if (item->module == BUILTIN) {
      check_builtin(item, name);
    } else {
      int hidden;
      if (!find_export(tree, &import.module, &import.name, &hidden))
        fail_at(name.span, "C308", hidden ? "'%s' is private. Write 'export' before it in '%.150s'"
                                          : "Unknown name '%s' in '%.150s'", name.text, item->name.text);
    }
    if (item->exported) {
      if (is_exported_twice(script, item, i)) fail_at(local.span, "C202", "Duplicate export '%s'", local.text);
      continue;
    }
    if (find_import(local.text)) fail_at(local.span, "C202", "Duplicate import '%s'", local.text);
    Imports *list = &imports[module];
    APPEND(list->items, list->count, list->capacity, import);
  }
}

static Implementation *declare_impl(const Item *item) {
  Name name = item->name;
  Generic *generic = find_generic(name.text);
  Implementation *impl = allocate(sizeof *impl);
  *impl = (Implementation){ .item = item, .module = module };
  Type target = generic ? generic->self : number_type(name.text) ? number_type(name.text)
              : same(name.text, "string") ? TEXT : same(name.text, "bool") ? BOOLEAN : named_type(name);
  int basic = target && target < VOID;
  int named = target >= FIRST_ENUM && *definition(target)->name && !definition(target)->base && !is_failure(target);
  if (!named && !(basic && item->type)) {
    if (item->type) fail_at(name.span, "C258", "Expected a struct, an enum or a basic type after 'for'");
    fail_at(name.span, "C258", basic ? "Use an interface to add methods to '%s'"
                                     : "Expected a struct or an enum after 'impl'", name.text);
  }
  if (generic ? item->generic_count != generic->scope.count : item->generic_count)
    fail_at(name.span, "C315", generic ? "Write the type parameters, as in impl %s<T>" : "'%s' has no type parameters", name.text);
  impl->target = target;
  // An impl can rename the parameters of its type and add limits.
  impl->scope = declare_parameters((Scope){0}, item->generics, item->generic_count);
  if (generic) impl->scope.types = generic->scope.types;
  for (unsigned i = 0; generic && i < impl->scope.count; i++)
    for (size_t j = 0; j < generic->scope.bounds[i].count; j++) {
      Bounds *bounds = &impl->scope.bounds[i];
      APPEND(bounds->items, bounds->count, bounds->capacity, generic->scope.bounds[i].items[j]);
    }
  resolve_bounds(&impl->scope, item->generics, item->generic_count);
  unsigned home = basic ? BUILTIN : definition(target)->module;
  if (!item->type) {
    if (home != module) fail_at(name.span, "C258", "'impl' must be in the file that declares '%s'", name.text);
    return impl;
  }
  Scope outer = scope;
  scope = impl->scope;
  Bound bound = applied_interface(item->type);
  impl->interface = bound.interface;
  impl->arguments = bound.arguments;
  if (basic && bound.interface->module != module)
    fail_at(name.span, "C326", "This impl must be in the file that declares '%s'", item->type->name.text);
  if (home != module && bound.interface->module != module)
    fail_at(name.span, "C326", "This impl must be in the file that declares '%s' or '%s'", item->type->name.text, name.text);
  for (size_t i = 0; i < implementation_count; i++)
    if (implementations[i]->interface == bound.interface && implementations[i]->target == target)
      fail_at(name.span, "C324", "'%s' already implements '%s'", name.text, item->type->name.text);
  require_bounds(&bound.interface->scope, with_self(target, bound.arguments, bound.interface->scope.count - 1), 1,
                 item->type->name.span);
  scope = outer;
  return impl;
}

static void declare_impls(void) {
  for (module = 0; module < tree->count; module++) {
    const Script *script = tree->scripts[module];
    for (size_t i = 0; i < script->count; i++) {
      if (script->items[i].kind != ITEM_IMPL) continue;
      Implementation *impl = declare_impl(&script->items[i]);
      APPEND(implementations, implementation_count, implementation_capacity, impl);
    }
  }
  impls_ready = 1;
  Scope outer = scope;
  for (size_t i = 0; i < bound_check_count; i++) {
    const BoundCheck *check = &bound_checks[i];
    scope = check->scope;
    require_bounds(check->wanted, check->arguments, check->first, check->span);
  }
  scope = outer;
}

static void declare_method(const FunctionNode *node, Type owner, size_t position, Scope outer) {
  Scope parameters = declare_parameters(outer, node->generics, node->generic_count);
  resolve_bounds(&parameters, node->generics, node->generic_count);
  declare_function(node, owner, position, parameters, NULL);
}

static void declare_functions(const Script *script) {
  const Implementation *impl = NULL;
  for (size_t i = 0; i < script->count; i++) {
    const Item *item = &script->items[i];
    if (item->kind == ITEM_IMPL) {
      size_t index = 0;
      while (implementations[index]->item != item) index++;
      impl = implementations[index];
    } else if (item->kind == ITEM_INTERFACE) {
      const Interface *interface = find_interface(item->name.text);
      for (size_t j = 0; j < item->method_count; j++)
        declare_method(item->methods[j], interface->self, i, interface->scope);
    } else if (item->kind == ITEM_FUNCTION) {
      int method = item->function->owner.text != NULL;
      declare_method(item->function, method ? impl->target : EMPTY, i, method ? impl->scope : (Scope){0});
      if (method) functions[function_count - 1]->impl = impl->item;
    }
  }
}

// The method has the signature that the interface asks for.
static int matches_interface(const Function *method, const Function *wanted, const Implementation *impl) {
  unsigned own = impl->scope.count, shared = impl->interface->scope.count;
  if (method->receiver != wanted->receiver || method->count != wanted->count ||
      method->scope.count - own != wanted->scope.count - shared) return 0;
  Type *types = allocate(wanted->scope.count * sizeof *types);
  types[0] = impl->target;
  for (unsigned i = 1; i < shared; i++) types[i] = impl->arguments[i - 1];
  for (unsigned i = shared; i < wanted->scope.count; i++) types[i] = method->scope.types[own + i - shared];
  Span none = {0};
  for (size_t i = method->receiver; i < method->count; i++)
    if (method->parameters[i] != replace(&wanted->scope, types, wanted->parameters[i], none)) return 0;
  if (method->result != replace(&wanted->scope, types, wanted->result, none)) return 0;
  // The method cannot ask its own parameters for more than the interface.
  for (unsigned i = shared; i < wanted->scope.count; i++) {
    const Bounds *asked = &method->scope.bounds[own + i - shared], *given = &wanted->scope.bounds[i];
    for (size_t j = 0; j < asked->count; j++) {
      const Bound *bound = &asked->items[j];
      int found = 0;
      for (size_t k = 0; k < given->count && !found; k++) {
        found = given->items[k].interface == bound->interface;
        for (unsigned l = 0; found && l + 1 < bound->interface->scope.count; l++)
          found = replace(&wanted->scope, types, given->items[k].arguments[l], none) == bound->arguments[l];
      }
      if (!found) return 0;
    }
  }
  return 1;
}

static const char *signature(const Function *wanted, const Implementation *impl) {
  unsigned shared = impl->interface->scope.count;
  Type *types = allocate(wanted->scope.count * sizeof *types);
  types[0] = impl->target;
  for (unsigned i = 1; i < shared; i++) types[i] = impl->arguments[i - 1];
  for (unsigned i = shared; i < wanted->scope.count; i++) types[i] = wanted->scope.types[i];
  char *text = allocate(200);
  size_t used = snprintf(text, 200, "%sfn %.60s(", wanted->receiver ? "" : "static ", wanted->name);
  for (size_t i = 0; i < wanted->count && used < 190; i++) {
    const char *name = wanted->node->parameters[i].name.text;
    Type type = replace(&wanted->scope, types, wanted->parameters[i], (Span){0});
    if (!i && wanted->receiver) used += snprintf(text + used, 200 - used, "this");
    else used += snprintf(text + used, 200 - used, "%s%s: %s", i ? ", " : "", name, type_text(type));
  }
  Type result = replace(&wanted->scope, types, wanted->result, (Span){0});
  if (used < 190) snprintf(text + used, 200 - used, ") -> %s", type_text(result));
  return text;
}

// A name must mean the same method in the type and in every interface.
static void check_impl(const Implementation *impl) {
  const Interface *interface = impl->interface;
  const Item *item = impl->item;
  for (size_t i = 0; i < function_count; i++)
    if (functions[i]->impl == item && functions[i]->origin == functions[i] && !find_function(interface->self, functions[i]->name, NULL))
      fail_at(functions[i]->node->name.span, "C322", "'%s' has no method '%s'. Put it in 'impl %s'", item->type->name.text,
              functions[i]->name, item->name.text);
  for (size_t i = 0; i < interface->item->method_count; i++) {
    const char *name = interface->item->methods[i]->name.text;
    const Function *wanted = find_function(interface->self, name, NULL);
    const Function *method = find_function(impl->target, name, NULL);
    if (impl->target == TEXT && text_method(name))
      fail_at(item->name.span, "C324", "'string' already has a method '%s'", name);
    if (method && method->impl != item)
      fail_at(method->node->name.span, "C324", "'%s' also gets '%s' from the interface '%s'", item->name.text, name,
              item->type->name.text);
    for (size_t j = 0; j < implementation_count && implementations[j] != impl; j++)
      if (implementations[j]->target == impl->target && implementations[j]->interface &&
          find_function(implementations[j]->interface->self, name, NULL))
        fail_at(item->name.span, "C324", "'%s' already gets '%s' from the interface '%s'", item->name.text, name,
                implementations[j]->item->type->name.text);
    if (find_member(impl->target, name) >= 0)
      fail_at(item->name.span, "C257", "Method '%s' conflicts with a %s", name, is_enum(impl->target) ? "variant" : "field");
    if (!method && wanted->node->is_required)
      fail_at(item->name.span, "C322", "'%s' needs '%.180s'", item->name.text, signature(wanted, impl));
    if (method && !matches_interface(method, wanted, impl))
      fail_at(method->node->name.span, "C323", "'%s' asks for '%.180s'", item->type->name.text, signature(wanted, impl));
  }
}

static void export_types(Module *result) {
  static const ModuleKind kinds[] = {
    [ENUM] = MODULE_ENUM, [OPTION] = MODULE_OPTION, [RESULT] = MODULE_RESULT,
    [RECORD] = MODULE_STRUCT, [METHOD] = MODULE_METHOD, [LIST] = MODULE_LIST, [ARRAY] = MODULE_ARRAY,
  };
  result->type_count = type_count;
  result->types = allocate(type_count * sizeof *result->types);
  for (size_t i = 0; i < type_count; i++) {
    Definition *source = types[i];
    ModuleType *target = &result->types[i];
    *target = (ModuleType){ .kind = source->base || source->abstract ? MODULE_VIEW : kinds[source->kind], .count = source->count,
                            .length = source->length, .function = source->method, .bound = source->bound };
    if (source->kind == METHOD) continue;
    target->members = allocate(source->count * sizeof *target->members);
    for (unsigned j = 0; j < source->count; j++) target->members[j] = layout(source->members[j].payload);
  }
}

static void export_functions(Module *result) {
  result->function_count = function_count;
  result->functions = allocate(function_count * sizeof *result->functions);
  for (size_t i = 0; i < function_count; i++) {
    Function *source = functions[i];
    ModuleFunction *target = &result->functions[i];
    *target = (ModuleFunction){ .name = source->name, .parameter_count = source->count,
                                .result = layout(source->result), .body = source->body, .skipped = source->abstract };
    target->parameters = allocate(source->count * sizeof *target->parameters);
    for (size_t j = 0; j < source->count; j++) target->parameters[j] = layout(source->parameters[j]);
  }
}

Module *check(const Tree *source) {
  Module *result = allocate(sizeof *result);
  tree = source;
  imports = allocate(tree->count * sizeof *imports);
  types = NULL;
  functions = NULL;
  locals = NULL;
  groups = NULL;
  variables = NULL;
  deferred = NULL;
  large_literals = NULL;
  aliases = NULL;
  generics = NULL;
  generic_count = generic_capacity = 0;
  scope = (Scope){0};
  instantiating = 0;
  interfaces = NULL;
  implementations = NULL;
  bound_checks = NULL;
  interface_count = interface_capacity = implementation_count = implementation_capacity = 0;
  bound_check_count = bound_check_capacity = impls_ready = 0;
  alias_count = alias_capacity = 0;
  large_count = large_capacity = 0;
  globals = (List){0};
  type_count = type_capacity = function_count = function_capacity = 0;
  local_count = local_capacity = group_count = group_capacity = 0;
  variable_count = variable_capacity = deferred_count = deferred_capacity = 0;
  loop_depth = block_level = origin = 0;
  loop_floor = test_depth = 0;
  testing = 0;
  tests = NULL;
  test_count = test_capacity = 0;
  move_floor = 0;
  expected_type = EMPTY;
  active = NULL;
  types_ready = 0;
  new_group(NULL);  // Reserve zero for unknown records.
  module = BUILTIN;
  standard_types();
  for (module = 0; module < tree->count; module++) {
    const Script *script = tree->scripts[module];
    for (size_t i = 0; i < script->count; i++)
      if (script->items[i].kind == ITEM_IMPORT) import_names(script, &script->items[i]);
  }
  define_types();

  // Declare every name first. Main code runs next because it decides the
  // types of the global variables that functions use.
  declare_impls();
  for (module = 0; module < tree->count; module++) declare_functions(tree->scripts[module]);
  for (size_t i = 0; i < implementation_count; i++)
    if (implementations[i]->interface) check_impl(implementations[i]);
  region = &result->main;
  int reachable = 1;
  for (module = 0; module < tree->count; module++) {
    const Script *script = tree->scripts[module];
    for (size_t i = 0; i < script->count; i++) {
      const Item *item = &script->items[i];
      if (item->kind != ITEM_STATEMENT) continue;
      if (!reachable) fail_at(item->start, "C214", "Unreachable statement");
      item_position = i;
      reachable = statement(item->statement) & FALLTHROUGH;
    }
  }
  for (size_t i = 0; i < function_count; i++) check_function(functions[i]);
  check_deferred();

  export_types(result);
  export_functions(result);
  result->tests = tests;
  result->test_count = test_count;
  result->global_count = globals.count;
  result->globals = allocate(globals.count * sizeof *result->globals);
  for (size_t i = 0; i < globals.count; i++) result->globals[i] = layout(variables[globals.items[i]]->global.type);
  return result;
}
