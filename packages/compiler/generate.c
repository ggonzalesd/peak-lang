#include "internal.h"
#include <string.h>

static const Module *module;
static Program *target;

static void emit(unsigned byte) {
  if (target->length == LIMIT) fail("C901", "Program too large");
  target->code[target->length++] = byte;
}

static void emit_id(unsigned id) {
  if (id > 255) fail("C901", "Program too large");
  emit(id);
}

static size_t reserve_length(void) {
  emit(0);
  emit(0);
  return target->length;
}

static void patch_length(size_t field, size_t start) {
  size_t length = target->length - start;
  target->code[field - 2] = length;
  target->code[field - 1] = length >> 8;
}

static void emit_region(const Region *region);

static void emit_sized(const Region *region) {
  size_t start = reserve_length();
  emit_region(region);
  patch_length(start, start);
}

static void emit_function(unsigned index) {
  const ModuleFunction *fn = &module->functions[index];
  emit('D');
  emit_id(index);
  emit_id(fn->parameter_count);
  for (unsigned i = 0; i < fn->parameter_count; i++) emit_id(fn->parameters[i]);
  emit_id(fn->result);
  emit_sized(&fn->body);
}

static void emit_instruction(const Instruction *i) {
  static const char simple[] = {
    [IR_RETURN] = 'U', [IR_TEST] = 'J', [IR_UNWRAP] = 'u', [IR_PROPAGATE] = '?', [IR_READ_LINE] = 'r',
    [IR_WRITE] = 'W', [IR_WRITE_ERROR] = 'E', [IR_ADD] = '+', [IR_SUBTRACT] = '-', [IR_MULTIPLY] = '*',
    [IR_EQUAL] = '=', [IR_DIFFERENT] = '~', [IR_LESS] = '<', [IR_LESS_EQUAL] = '[',
    [IR_GREATER] = '>', [IR_GREATER_EQUAL] = ']',
  };
  switch (i->op) {
    case IR_INTEGER:
      emit('N');
      for (int shift = 0; shift < 32; shift += 8) emit((i->number >> shift) & 255);
      break;
    case IR_TEXT:
      emit('S');
      for (const char *c = i->text; *c; c++) emit((unsigned char)*c);
      emit(0);
      break;
    case IR_BOOLEAN: emit(i->number ? 'T' : 'B'); break;
    case IR_GET: emit('L'); emit_id(i->index); break;
    case IR_SET: emit('V'); emit_id(i->index); break;
    case IR_MOVE: emit('t'); emit_id(i->index); break;
    case IR_FIELD: emit('f'); emit_id(i->index); break;
    case IR_SET_FIELD: emit('w'); emit_id(i->index); break;
    case IR_STRUCT:
      emit('F');
      emit_id(i->type);
      for (unsigned j = 0; j < i->count; j++) emit_id(i->order[j]);
      break;
    case IR_VARIANT: emit('Z'); emit_id(i->type); emit_id(i->index); break;
    case IR_FUNCTION: emit_function(i->index); break;
    case IR_CALL: emit('C'); emit_id(i->index); break;
    case IR_CALL_REFERENCE: emit('k'); emit_id(i->index); break;
    case IR_METHOD: emit('M'); emit_id(i->type); emit_id(i->index); emit(i->flag); break;
    case IR_IF:
    case IR_IF_VARIANT: {
      emit(i->op == IR_IF ? 'I' : 'm');
      if (i->op == IR_IF_VARIANT) {
        emit_id((unsigned)i->number);
        emit_id(i->type);
        if (i->type) emit_id(i->index);
      }
      size_t yes = reserve_length();
      size_t both = reserve_length();
      emit_region(&i->body);
      patch_length(yes, both);
      emit_region(&i->otherwise);
      patch_length(both, both);
      break;
    }
    case IR_MATCH: {
      emit('j');
      emit_id(i->type);
      size_t total = reserve_length();
      for (unsigned j = 0; j < i->count; j++) {
        const Case *arm = &i->cases[j];
        emit_id(arm->tag);
        emit_id(arm->payload);
        if (arm->payload) emit_id(arm->slot);
        emit_sized(&arm->body);
      }
      patch_length(total, total);
      break;
    }
    case IR_LOOP: emit('P'); emit_sized(&i->body); break;
    case IR_RANGE: emit(i->flag ? 'H' : 'G'); emit_id(i->index); emit_sized(&i->body); break;
    case IR_BREAK:
    case IR_CONTINUE: {
      int stop = i->op == IR_BREAK;
      if (i->index) {
        emit(stop ? 'X' : 'Y');
        emit_id(i->index);
      } else {
        emit(stop ? 'K' : 'A');
      }
      break;
    }
    case IR_RECOVER:
      emit(i->flag ? 'b' : 'c');
      if (i->flag) emit_id(i->index);
      emit_sized(&i->body);
      break;
    default: emit(simple[i->op]);
  }
}

static void emit_region(const Region *region) {
  for (const Instruction *i = region->first; i; i = i->next) emit_instruction(i);
}

static void emit_types(void) {
  static const char kinds[] = { [MODULE_STRUCT] = 'R', [MODULE_ENUM] = 'Q', [MODULE_OPTION] = 'q', [MODULE_RESULT] = 'd' };
  for (size_t i = 0; i < module->type_count; i++) {
    const ModuleType *type = &module->types[i];
    if (type->kind == MODULE_VIEW || type->kind == MODULE_METHOD) continue;
    emit(kinds[type->kind]);
    emit_id(FIRST_ENUM + i);
    emit_id(type->count);
    for (unsigned j = 0; j < type->count; j++) emit_id(type->members[j]);
  }
}

void generate(const Module *source, Program *program) {
  module = source;
  target = program;
  target->length = 0;
  if (module->uses_types) emit_types();
  emit_region(&module->main);
}
