#include "derive.h"
#include <stdio.h>
#include <string.h>
#include "internal.h"

static Name named(const char *text, Span span) {
  return (Name){ .text = text, .span = span, .after = span };
}

static Expr *expression(ExprKind kind, Expr *left, Span span) {
  Expr *result = allocate(sizeof *result);
  *result = (Expr){ .kind = kind, .start = span, .mark = span, .after = span, .close = span, .left = left };
  return result;
}

static Expr *variable(const char *name, Span span) {
  Expr *result = expression(EXPR_NAME, NULL, span);
  result->name = named(name, span);
  return result;
}

static Expr *text(const char *value, Span span) {
  Expr *result = expression(EXPR_TEXT, NULL, span);
  result->text = value;
  return result;
}

static Expr *number(uint64_t value, Span span) {
  Expr *result = expression(EXPR_INTEGER, NULL, span);
  result->number = value;
  return result;
}

static Expr *member(Expr *left, const char *name, Span span) {
  Expr *result = expression(EXPR_MEMBER, left, span);
  result->name = named(name, span);
  return result;
}

static Expr *group(ExprKind kind, Expr *left, size_t count, Expr *const *values, Span span) {
  Expr *result = expression(kind, left, span);
  result->arguments = allocate(count * sizeof *values);
  memcpy(result->arguments, values, count * sizeof *values);
  result->argument_count = count;
  return result;
}

static Expr *call(const char *function, TypeNode *type, size_t count, Expr *const *values, Span span) {
  Expr *name = variable(function, span);
  if (type) {
    name->type = allocate(sizeof *name->type);
    *name->type = (TypeNode){ .name = name->name, .parameter_count = 1 };
    name->type->parameters = allocate(sizeof type);
    name->type->parameters[0] = type;
  }
  return group(EXPR_CALL, name, count, values, span);
}

static Statement *statement(StatementKind kind, Expr *value, Span span) {
  Statement *result = allocate(sizeof *result);
  *result = (Statement){ .kind = kind, .start = span, .mark = span, .value = value };
  return result;
}

static TypeNode *type_name(const char *name, Span span) {
  TypeNode *result = allocate(sizeof *result);
  result->name = named(name, span);
  return result;
}

static const char *label(const Member *field) {
  return field->label ? field->label : field->name.text;
}

static Expr *pair(const char *name, Expr *value, Span span) {
  return group(EXPR_TUPLE, NULL, 2, (Expr *[]){ text(name, span), value }, span);
}

// object([("name", encoded(this.name)), ...])
static Expr *encode_struct(const Item *type, Span span) {
  Expr **fields = allocate(type->member_count * sizeof *fields);
  for (size_t i = 0; i < type->member_count; i++) {
    const Member *field = &type->members[i];
    Expr *value = member(variable("this", span), field->name.text, field->name.span);
    fields[i] = pair(label(field), call("@encoded", NULL, 1, &value, field->name.span), field->name.span);
  }
  Expr *list = group(EXPR_LIST, NULL, type->member_count, fields, span);
  return call("@object", NULL, 1, &list, span);
}

// match this { .A => tag("A"), .B(v0) => object([("B", encoded(v0))]), ... }
static Expr *encode_enum(const Item *type, Span span) {
  Expr *match = expression(EXPR_MATCH, NULL, span);
  match->right = variable("this", span);
  match->arms = allocate(type->member_count * sizeof *match->arms);
  for (size_t i = 0; i < type->member_count; i++) {
    const Member *variant = &type->members[i];
    Span at = variant->name.span;
    size_t count = variant->payload_count;
    Arm *arm = &match->arms[match->arm_count++];
    arm->pattern = (Pattern){ .start = at, .variant = variant->name, .open = at, .binding_count = count };
    arm->pattern.bindings = allocate(count * sizeof(Name));
    Expr **values = allocate((count + 1) * sizeof *values);
    for (size_t j = 0; j < count; j++) {
      char *name = allocate(24);
      snprintf(name, 24, "@%zu", j);
      arm->pattern.bindings[j] = named(name, at);
      Expr *value = variable(name, at);
      values[j] = call("@encoded", NULL, 1, &value, at);
    }
    Expr *result = text(label(variant), at);
    if (count > 1) {
      Expr *list = group(EXPR_LIST, NULL, count, values, at);
      values[0] = call("@list", NULL, 1, &list, at);
    }
    if (count) {
      Expr *field = pair(label(variant), values[0], at);
      Expr *list = group(EXPR_LIST, NULL, 1, &field, at);
      result = call("@object", NULL, 1, &list, at);
    } else {
      result = call("@tag", NULL, 1, &result, at);
    }
    arm->body = (Body){ .start = at, .close = at, .value = result };
  }
  return match;
}

// Self { name: field<string>(data, "name")?, ... }
static Expr *decode_struct(const Item *type, Span span) {
  Expr *result = expression(EXPR_STRUCT, NULL, span);
  result->name = named("Self", span);
  result->fields = allocate(type->member_count * sizeof *result->fields);
  for (size_t i = 0; i < type->member_count; i++) {
    const Member *field = &type->members[i];
    Span at = field->name.span;
    Expr *value = call("@field", field->type, 2, (Expr *[]){ variable("@data", at), text(label(field), at) }, at);
    result->fields[result->field_count++] = (FieldValue){ field->name, expression(EXPR_PROPAGATE, value, at) };
  }
  return result;
}

// if is_case(data, "B") { return Self.B(part<int>(data, "B", 0, 1)?); } and so on.
static Block decode_enum(const Item *type, Span span) {
  Block result = { allocate((type->member_count + 1) * sizeof(Statement *)), 0 };
  Expr **names = allocate(type->member_count * sizeof *names);
  for (size_t i = 0; i < type->member_count; i++) {
    const Member *variant = &type->members[i];
    Span at = variant->name.span;
    size_t count = variant->payload_count;
    names[i] = text(label(variant), at);
    Expr *value = member(variable("Self", at), variant->name.text, at);
    Expr **values = allocate(count * sizeof *values);
    for (size_t j = 0; j < count; j++) {
      Expr *part = call("@part", variant->payload[j], 4,
                        (Expr *[]){ variable("@data", at), text(label(variant), at), number(j, at), number(count, at) }, at);
      values[j] = expression(EXPR_PROPAGATE, part, at);
    }
    if (count) value = group(EXPR_CALL, value, count, values, at);
    Expr *condition = call("@is_case", NULL, 2, (Expr *[]){ variable("@data", at), text(label(variant), at) }, at);
    Statement *branch = statement(STATEMENT_IF, condition, at);
    branch->body.statements = allocate(sizeof(Statement *));
    branch->body.statements[branch->body.count++] = statement(STATEMENT_RETURN, value, at);
    result.statements[result.count++] = branch;
  }
  Expr *list = group(EXPR_LIST, NULL, type->member_count, names, span);
  Expr *error = call("@no_case", NULL, 2, (Expr *[]){ variable("@data", span), list }, span);
  result.statements[result.count++] = statement(STATEMENT_FAIL, error, span);
  return result;
}

void derive(const Item *type, Derive interface, Span span, Item items[2]) {
  int encode = interface == DERIVE_ENCODE;
  TypeNode *wanted = type_name(encode ? "@Encode" : "@Decode", span);
  Item header = { .kind = ITEM_IMPL, .start = span, .name = type->name, .type = wanted, .generic_count = type->generic_count };
  header.name.span = header.name.after = span;
  // Every type parameter needs the same interface.
  header.generics = allocate(type->generic_count * sizeof *header.generics);
  for (size_t i = 0; i < type->generic_count; i++) {
    const TypeParameter *source = &type->generics[i];
    TypeParameter *target = &header.generics[i];
    *target = *source;
    target->bounds = allocate((source->bound_count + 1) * sizeof *target->bounds);
    for (size_t j = 0; j < source->bound_count; j++) target->bounds[j] = source->bounds[j];
    target->bounds[target->bound_count++] = wanted;
  }
  FunctionNode *function = allocate(sizeof *function);
  *function = (FunctionNode){ .name = named(encode ? "encode" : "decode", span), .owner = header.name, .is_static = !encode,
                              .first = span, .after = span, .parameter_count = 1 };
  function->parameters = allocate(sizeof *function->parameters);
  if (encode) {
    function->parameters[0].name = named("this", span);
    function->result = type_name("@Data", span);
  } else {
    function->parameters[0] = (Parameter){ .name = named("@data", span), .type = type_name("@Data", span) };
    function->result = type_name("Self", span);
    function->error = type_name("@DataError", span);
  }
  if (!encode && !type->record) {
    function->body = decode_enum(type, span);
  } else {
    Expr *value = !encode ? decode_struct(type, span) : type->record ? encode_struct(type, span) : encode_enum(type, span);
    function->body.statements = allocate(sizeof(Statement *));
    function->body.statements[function->body.count++] = statement(STATEMENT_RETURN, value, span);
  }
  items[0] = header;
  items[1] = (Item){ .kind = ITEM_FUNCTION, .start = span, .function = function };
}

Item derive_import(void) {
  static const char *const names[] = { "@Data", "@DataError", "@Encode", "@Decode", "@encoded", "@object", "@list", "@tag",
                                       "@field", "@part", "@is_case", "@no_case" };
  enum { COUNT = sizeof names / sizeof *names };
  Item item = { .kind = ITEM_IMPORT, .name = { .text = "std/data" }, .name_count = COUNT };
  item.names = allocate(COUNT * sizeof(Name));
  item.locals = allocate(COUNT * sizeof(Name));
  for (size_t i = 0; i < COUNT; i++) {
    item.names[i].text = names[i] + 1;
    item.locals[i].text = names[i];
  }
  return item;
}
