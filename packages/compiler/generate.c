#include "internal.h"
#include "bytecode/number.h"
#include <stdlib.h>
#include <string.h>

typedef struct {
  size_t offset;
  Span span;
} Mark;

typedef struct {
  unsigned char *bytes;
  size_t count, capacity;
  Mark *marks;  // Source positions by increasing offset.
  size_t mark_count, mark_capacity;
} Buffer;

static unsigned *type_ids;
static unsigned *function_ids;
static unsigned native_calls;
static unsigned first_slot;  // Of the function being written.

static void emit(Buffer *out, unsigned char byte) {
  APPEND(out->bytes, out->count, out->capacity, byte);
}

static void emit_number(Buffer *out, uint64_t value) {
  for (; value > 127; value >>= 7) emit(out, (value & 127) | 128);
  emit(out, value);
}

static void emit_type(Buffer *out, unsigned type) {
  emit_number(out, type < FIRST_ENUM ? type : type_ids[type - FIRST_ENUM]);
}

static void emit_bytes(Buffer *out, const void *bytes, size_t count) {
  for (size_t i = 0; i < count; i++) emit(out, ((const unsigned char *)bytes)[i]);
}

// Lengths have a variable size, so build each body before its prefix.
static void emit_sized(Buffer *out, const Buffer *body) {
  if (body->count > UINT32_MAX) fail("C901", "Program too large");
  emit_number(out, body->count);
  for (size_t i = 0; i < body->mark_count; i++) {
    Mark mark = body->marks[i];
    mark.offset += out->count;
    APPEND(out->marks, out->mark_count, out->mark_capacity, mark);
  }
  emit_bytes(out, body->bytes, body->count);
}

static void emit_region(Buffer *out, const Region *region);

static void emit_slot(Buffer *out, char code, unsigned slot) {
  emit(out, code);
  emit_number(out, slot - first_slot);
}

// The captured values are the fields of a record in the first slot.
static void emit_capture(Buffer *out, unsigned index) {
  emit_slot(out, 'L', 0);
  emit(out, 'f');
  emit_number(out, index);
}

static void emit_body(Buffer *out, const Region *region) {
  Buffer body = {0};
  emit_region(&body, region);
  emit_sized(out, &body);
}

static void emit_instruction(Buffer *out, const Instruction *i) {
  static const char codes[] = {
    [IR_GET] = 'L', [IR_SET] = 'V', [IR_ASSIGN] = 's', [IR_MOVE] = 't', [IR_UNIT] = 'n', [IR_DROP] = 'D', [IR_FIELD] = 'f', [IR_SET_FIELD] = 'w',
    [IR_CALL] = 'C', [IR_CALL_REFERENCE] = 'k', [IR_BREAK] = 'K', [IR_CONTINUE] = 'A',
    [IR_RETURN] = 'U', [IR_TEST] = 'J', [IR_UNWRAP] = 'u', [IR_UNWRAP_OPTION] = '1', [IR_PROPAGATE] = '?', [IR_READ_LINE] = 'r',
    [IR_WRITE] = 'W', [IR_WRITE_ERROR] = 'E', [IR_ADD] = '+', [IR_SUBTRACT] = '-', [IR_MULTIPLY] = '*',
    [IR_DIVIDE] = '/', [IR_REMAINDER] = '%', [IR_NEGATE] = '_', [IR_NOT] = '!', [IR_CONCAT] = '$',
    [IR_EQUAL] = '=', [IR_DIFFERENT] = '~', [IR_LESS] = '<', [IR_LESS_EQUAL] = '[',
    [IR_GREATER] = '>', [IR_GREATER_EQUAL] = ']',
    [IR_BIT_AND] = '&', [IR_BIT_OR] = '|', [IR_BIT_XOR] = '^', [IR_BIT_NOT] = '`',
    [IR_LIST] = '#', [IR_FILL] = '"', [IR_INDEX] = '(', [IR_INDEX_ARRAY] = ')', [IR_INDEX_KEEP] = '\\',
    [IR_SET_INDEX] = ';', [IR_DUPLICATE] = '2',
    [IR_SHIFT_LEFT] = '{', [IR_SHIFT_RIGHT] = '}',
    [IR_CONVERT] = 'v', [IR_CONVERT_CHECKED] = 'Y', [IR_WRAP] = 'y',
  };
  switch (i->op) {
    case IR_INTEGER:
      if (i->type == INTEGER) {
        emit(out, 'N');
      } else {
        emit(out, 'i');
        emit(out, i->type);
      }
      emit_number(out, i->number < 0 ? ~((uint64_t)i->number << 1) : (uint64_t)i->number << 1);
      break;
    case IR_REAL: {
      emit(out, 'R');
      emit(out, i->type);
      Number value = { .real = i->real };
      for (unsigned shift = 0; shift < 64; shift += 8) emit(out, (uint64_t)value.integer >> shift);
      break;
    }
    case IR_CONVERT: case IR_CONVERT_CHECKED: case IR_WRAP:
      emit(out, codes[i->op]);
      emit(out, i->operand);
      emit_type(out, i->type);
      break;
    case IR_LIST:
      emit(out, codes[i->op]);
      emit_type(out, i->type);
      emit_number(out, i->count);
      break;
    case IR_FILL: case IR_INDEX:
      emit(out, codes[i->op]);
      emit_type(out, i->type);
      break;
    case IR_NATIVE: {
      size_t length = strlen(i->text);
      emit(out, '0');
      emit_number(out, native_calls++);
      emit_number(out, length);
      emit_bytes(out, i->text, length);
      break;
    }
    case IR_LIST_METHOD:
      emit(out, '@');
      emit(out, i->index);
      emit_type(out, i->operand);
      emit_type(out, i->type);
      break;
    case IR_EACH_ITEM:
      emit_slot(out, ':', i->index);
      emit_body(out, &i->body);
      break;
    case IR_TEXT_METHOD:
      emit(out, 'O');
      emit(out, i->index);
      emit_type(out, i->type);
      break;
    case IR_EACH:
      emit(out, 'X');
      emit_slot(out, i->operand, i->index);
      emit_body(out, &i->body);
      break;
    case IR_ARRANGE:
      emit(out, 'd');
      emit_number(out, i->count);
      for (unsigned j = 0; j < i->count; j++) emit_number(out, i->order[j]);
      break;
    case IR_HASH:
      emit(out, 'q');
      emit(out, i->operand);
      break;
    case IR_PARSE:
      emit(out, 'p');
      emit_type(out, i->type);
      break;
    case IR_FORMAT:
      emit(out, 'e');
      emit(out, i->operand);
      break;
    case IR_TEXT:
      emit(out, 'S');
      emit_bytes(out, i->text, strlen(i->text) + 1);
      break;
    case IR_BOOLEAN: emit(out, i->number ? 'T' : 'B'); break;
    case IR_GET: case IR_SET: case IR_ASSIGN:
      if (i->global && i->global->used) {
        emit(out, i->op == IR_GET ? 'g' : 'h');
        emit_number(out, i->global->index);
        break;
      }
      // Fall through.
    case IR_MOVE:
      if (i->box && i->box->shared && i->op == IR_ASSIGN) {
        emit(out, 'w');
        emit(out, 0);
        break;
      }
      if (i->box && i->box->shared && i->op == IR_SET) {
        emit(out, 'F');
        emit_type(out, i->box->type);
        emit(out, 0);
      }
      if (i->box && i->box->shared && i->op != IR_SET) {
        emit_slot(out, 'L', i->index);
        if (i->flag) break;
        emit(out, 'f');
        emit(out, 0);
        break;
      }
      emit_slot(out, codes[i->op], i->index);
      break;
    case IR_CAPTURE:
      emit_capture(out, i->index);
      if (i->flag || !i->box || !i->box->shared) break;
      emit(out, 'f');
      emit(out, 0);
      break;
    case IR_BOX:
      // An assignment to a shared variable needs its record below the value.
      if (!i->box->shared) break;
      if (i->flag) emit_capture(out, i->index);
      else emit_slot(out, 'L', i->index);
      break;
    case IR_CLOSURE:
      emit(out, 'z');
      emit_type(out, i->type);
      emit_number(out, function_ids[i->index]);
      break;
    case IR_FIELD: case IR_SET_FIELD:
    case IR_CALL: case IR_CALL_REFERENCE: case IR_BREAK: case IR_CONTINUE: case IR_CONCAT:
      emit(out, codes[i->op]);
      emit_number(out, i->op == IR_CALL ? function_ids[i->index] : i->index);
      break;
    case IR_STRUCT:
      emit(out, 'F');
      emit_type(out, i->type);
      for (unsigned j = 0; j < i->count; j++) emit_number(out, i->order[j]);
      break;
    case IR_VARIANT:
      emit(out, 'Z');
      emit_type(out, i->type);
      emit_number(out, i->index);
      break;
    case IR_METHOD:
      emit(out, 'M');
      emit_type(out, i->type);
      break;
    case IR_IF:
      emit(out, 'I');
      emit_body(out, &i->body);
      emit_body(out, &i->otherwise);
      break;
    case IR_IF_VARIANT:
      emit(out, 'm');
      emit_number(out, (uint64_t)i->number);
      emit_number(out, i->type ? (uint64_t)i->index - first_slot + 1 : 0);
      emit_body(out, &i->body);
      emit_body(out, &i->otherwise);
      break;
    case IR_MATCH: {
      Buffer arms = {0};
      for (unsigned j = 0; j < i->count; j++) {
        const Case *arm = &i->cases[j];
        emit_number(&arms, arm->tag);
        emit_number(&arms, arm->payload ? (uint64_t)arm->slot - first_slot + 1 : 0);
        emit_body(&arms, &arm->body);
      }
      emit(out, 'j');
      emit_type(out, i->type);
      emit_sized(out, &arms);
      break;
    }
    case IR_MATCH_VALUE: {
      Buffer arms = {0};
      for (unsigned j = 0; j < i->count; j++) {
        emit_body(&arms, &i->cases[j].test);
        emit_body(&arms, &i->cases[j].body);
      }
      emit(out, '.');
      emit_type(out, i->type);
      emit_number(out, (uint64_t)i->index - first_slot + 1);
      emit_sized(out, &arms);
      break;
    }
    case IR_AND:
    case IR_OR:
      emit(out, i->op == IR_AND ? 'a' : 'o');
      emit_body(out, &i->body);
      break;
    case IR_LOOP:
      emit(out, 'P');
      emit_body(out, &i->body);
      break;
    case IR_RANGE:
      emit(out, i->flag ? 'H' : 'G');
      emit_slot(out, i->operand, i->index);
      emit_body(out, &i->body);
      break;
    case IR_SELECTED:
      emit(out, '3');
      emit_number(out, i->index);
      emit_number(out, i->count);
      break;
    case IR_CASE: emit(out, '6'); break;
    case IR_TITLE: emit(out, '7'); break;
    case IR_ASSERT: emit(out, '5'); break;
    case IR_STOPS:
      emit(out, '8');
      emit(out, i->index);
      emit_body(out, &i->body);
      break;
    case IR_PRINTS:
      emit(out, '9');
      emit_body(out, &i->body);
      break;
    case IR_EVENT:
      emit(out, '4');
      emit(out, i->index);
      break;
    case IR_RECOVER:
      emit(out, 'c');
      emit_number(out, i->flag ? (uint64_t)i->index - first_slot + 1 : 0);
      emit_body(out, &i->body);
      break;
    default: {
      // Operators on int use plain instructions. Other numbers add the type.
      unsigned type = i->operand ? i->operand : i->type;
      if (i->op >= IR_ADD && type != INTEGER && is_number(type)) {
        emit(out, 'x');
        emit(out, type);
      }
      emit(out, codes[i->op]);
    }
  }
}

static void emit_region(Buffer *out, const Region *region) {
  for (const Instruction *i = region->first; i; i = i->next) {
    const Span *last = out->mark_count ? &out->marks[out->mark_count - 1].span : NULL;
    if (!last || last->file != i->span.file || last->line != i->span.line || last->column != i->span.column) {
      Mark mark = { out->count, i->span };
      APPEND(out->marks, out->mark_count, out->mark_capacity, mark);
    }
    emit_instruction(out, i);
  }
}

static unsigned char *detach(const Buffer *buffer) {
  unsigned char *copy = malloc(buffer->count);
  if (!copy) fail("C902", "Out of memory");
  return memcpy(copy, buffer->bytes, buffer->count);
}

static void emit_positions(Buffer *out, const Buffer *code) {
  size_t files = count_files(), offset = 0;
  emit_number(out, files);
  for (size_t i = 0; i < files; i++) {
    size_t length = strlen(file_path(i));
    emit_number(out, length);
    emit_bytes(out, file_path(i), length);
  }
  for (size_t i = 0; i < code->mark_count; i++) {
    const Mark *mark = &code->marks[i];
    emit_number(out, mark->offset - offset);
    emit_number(out, mark->span.file);
    emit_number(out, mark->span.line);
    emit_number(out, mark->span.column);
    offset = mark->offset;
  }
}

// Views and types with unknown parts exist only in the checker. The file
// numbers the remaining ones.
static void emit_types(Buffer *out, const Module *module) {
  static const char kinds[] = {
    [MODULE_STRUCT] = 'R', [MODULE_ENUM] = 'Q', [MODULE_OPTION] = 'q', [MODULE_RESULT] = 'd', [MODULE_METHOD] = 'M',
    [MODULE_LIST] = 'l', [MODULE_ARRAY] = 'a', [MODULE_FUNCTION] = 'c',
  };
  type_ids = allocate(module->type_count * sizeof *type_ids);
  unsigned count = 0;
  for (size_t i = 0; i < module->type_count; i++)
    if (module->types[i].kind != MODULE_VIEW) type_ids[i] = FIRST_ENUM + count++;
  emit_number(out, count);
  for (size_t i = 0; i < module->type_count; i++) {
    const ModuleType *type = &module->types[i];
    if (type->kind == MODULE_VIEW) continue;
    emit(out, kinds[type->kind]);
    if (type->kind == MODULE_METHOD) {
      emit_number(out, function_ids[type->function]);
      emit(out, type->bound);
      continue;
    }
    emit_number(out, type->count);
    for (unsigned j = 0; j < type->count; j++) emit_type(out, type->members[j]);
    if (type->kind == MODULE_ARRAY) emit_number(out, type->length);
  }
}

static char *duplicate(const char *text) {
  if (!text) return NULL;
  size_t size = strlen(text) + 1;
  char *copy = malloc(size);
  if (!copy) fail("C902", "Out of memory");
  return memcpy(copy, text, size);
}

// The program outlives the memory of the compiler.
static void copy_tests(const Module *module, Program *program) {
  if (!module->test_count) return;
  program->tests = calloc(module->test_count, sizeof *program->tests);
  if (!program->tests) fail("C902", "Out of memory");
  for (size_t i = 0; i < module->test_count; i++) {
    const Test *source = &module->tests[i];
    Test *target = &program->tests[program->test_count++];
    *target = (Test){ .kind = source->kind, .depth = source->depth, .has_cases = source->has_cases,
                      .timeout = source->timeout };
    target->name = duplicate(source->name);
    target->reason = duplicate(source->reason);
    target->stops = duplicate(source->stops);
  }
}

void generate(const Module *module, Program *program) {
  native_calls = 0;
  Buffer out = {0};
  unsigned functions = 0;
  function_ids = allocate(module->function_count * sizeof *function_ids);
  for (size_t i = 0; i < module->function_count; i++)
    if (!module->functions[i].skipped) function_ids[i] = functions++;
  emit_types(&out, module);
  emit_number(&out, functions);
  for (size_t i = 0; i < module->function_count; i++) {
    const ModuleFunction *fn = &module->functions[i];
    if (fn->skipped) continue;
    emit_number(&out, fn->parameter_count);
    for (unsigned j = 0; j < fn->parameter_count; j++) emit_type(&out, fn->parameters[j]);
    emit_type(&out, fn->result);
    first_slot = fn->first_slot;
    emit_body(&out, &fn->body);
  }
  first_slot = 0;
  emit_number(&out, module->global_count);
  for (size_t i = 0; i < module->global_count; i++) emit_type(&out, module->globals[i]);
  emit_region(&out, &module->main);
  if (out.count > UINT32_MAX) fail("C901", "Program too large");
  Buffer positions = {0};
  emit_positions(&positions, &out);
  if (positions.count > UINT32_MAX) fail("C901", "Program too large");
  program->code = detach(&out);
  program->length = out.count;
  program->positions = detach(&positions);
  program->positions_length = positions.count;
  copy_tests(module, program);
}
