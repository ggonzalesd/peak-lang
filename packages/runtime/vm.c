#include "vm.h"
#include "bytecode/number.h"
#include "bytecode/text.h"
#include <setjmp.h>
#include <stdlib.h>
#include <string.h>

typedef struct Record Record;

typedef struct {
  // The least significant byte holds the outermost variant.
  uint64_t tags;
  int64_t number;  // A float keeps its bits here. A union slows down every copy.
  Record *record;  // Struct identity or storage of a text built at runtime.
  const char *text;
} Value;

struct Record {
  Record *next;
  Record *pending;
  unsigned count;
  int marked;
  size_t cost;
  Value fields[];
};

enum { INITIAL_FIELD_BUDGET = 4096 };
// Stack addresses are indices, so growing the backing store cannot
// invalidate a caller's field references. Bound the reserve per VM run.
enum { MAX_LOCAL_FIELDS = 32768 };
enum { INPUT_LIMIT = 4096 };
// Nested regions run on the C stack. This also bounds recursion.
enum { MAX_REGIONS = 10000 };

typedef struct {
  // Only initialized slots in active scopes are GC roots.
  size_t base, used, size;
  size_t operands;
} Frame;

typedef struct {
  const Program *program;
  const unsigned char *code;
  size_t *offset;
  Record *records;
  size_t live_fields, field_budget;
  Value *stack;
  size_t depth, stack_capacity;
  // Variables of all active calls. Address them by index because a call
  // can move the array.
  Value *slots;
  size_t slot_capacity;
  Frame frames[MAX_CALLS + 1];
  unsigned call_depth;
  unsigned region_depth;
  Value *globals;
  Value *local_fields;
  unsigned field_top, field_capacity;
  // Verified loop exits unwind this many inner loops before taking effect.
  unsigned remaining_loops;
  char input_text[INPUT_LIMIT];
  size_t input_used;
  jmp_buf abort_run;
  const char *failure;
} VM;

static _Noreturn void fail(VM *vm, const char *message) {
  vm->failure = message;
  longjmp(vm->abort_run, 1);
}

static void *enlarge(VM *vm, void *items, size_t *capacity, size_t needed) {
  size_t larger = *capacity ? *capacity * 2 : 256;
  if (larger < needed) larger = needed;
  if (larger > SIZE_MAX / sizeof(Value)) fail(vm, "Out of memory");
  void *result = realloc(items, larger * sizeof(Value));
  if (!result) fail(vm, "Out of memory");
  *capacity = larger;
  return result;
}

static int reserve_fields(VM *vm, unsigned count) {
  unsigned needed = vm->field_top + count;
  if (needed <= vm->field_capacity) return 1;
  if (needed > MAX_LOCAL_FIELDS) return 0;
  unsigned capacity = vm->field_capacity ? vm->field_capacity * 2 : 256;
  if (capacity < needed) capacity = needed;
  if (capacity > MAX_LOCAL_FIELDS) capacity = MAX_LOCAL_FIELDS;
  Value *fields = realloc(vm->local_fields, capacity * sizeof(Value));
  if (!fields) return 0;
  vm->local_fields = fields;
  vm->field_capacity = capacity;
  return 1;
}

static void store(VM *vm, unsigned slot, Value value) {
  Frame *frame = &vm->frames[vm->call_depth];
  Value *variables = vm->slots + frame->base;
  if (slot >= frame->used) {
    while (frame->used < slot) variables[frame->used++] = (Value){0};
    frame->used = slot + 1;
  }
  variables[slot] = value;
}

static void mark(Record **pending, Record *record) {
  if (!record || record->marked) return;
  record->marked = 1;
  record->pending = *pending;
  *pending = record;
}

// Collect only at construction, while all initializer values are still on
// the operand stack. Enum wrappers preserve the underlying record pointer.
static void collect(VM *vm) {
  Record *pending = NULL;
  for (size_t i = 0; i < vm->depth; i++) mark(&pending, vm->stack[i].record);
  for (unsigned f = 0; f <= vm->call_depth; f++) {
    const Frame *frame = &vm->frames[f];
    for (size_t i = 0; i < frame->used; i++) mark(&pending, vm->slots[frame->base + i].record);
  }
  // Local structs can hold text built at runtime.
  for (unsigned i = 0; i < vm->field_top; i++) mark(&pending, vm->local_fields[i].record);
  for (size_t i = 0; i < vm->program->global_count; i++) mark(&pending, vm->globals[i].record);
  while (pending) {
    Record *record = pending;
    pending = record->pending;
    for (unsigned i = 0; i < record->count; i++) mark(&pending, record->fields[i].record);
  }

  Record **link = &vm->records;
  while (*link) {
    Record *record = *link;
    if (record->marked) {
      record->marked = 0;
      link = &record->next;
    } else {
      *link = record->next;
      vm->live_fields -= record->cost;
      free(record);
    }
  }
  vm->field_budget = vm->live_fields > SIZE_MAX / 2 ? SIZE_MAX : vm->live_fields * 2;
  if (vm->field_budget < INITIAL_FIELD_BUDGET) vm->field_budget = INITIAL_FIELD_BUDGET;
}

// Text bytes follow a record without fields.
static Record *allocate_record(VM *vm, unsigned count, size_t bytes) {
  size_t cost = count + bytes / sizeof(Value) + (count == 0);
  if (vm->live_fields > vm->field_budget || cost > vm->field_budget - vm->live_fields) collect(vm);
  Record *record = malloc(sizeof(Record) + count * sizeof(Value) + bytes);
  if (!record) fail(vm, "Out of memory");
  *record = (Record){ .next = vm->records, .count = count, .cost = cost };
  vm->records = record;
  vm->live_fields += cost;
  return record;
}

static void release_records(VM *vm) {
  while (vm->records) {
    Record *next = vm->records->next;
    free(vm->records);
    vm->records = next;
  }
  vm->live_fields = 0;
}

static Value input_error(const char *message) {
  return (Value){ .tags = FAILURE_TAG, .text = message };
}

static Value read_line(VM *vm) {
  size_t start = vm->input_used;
  int c;
  while ((c = getchar()) != EOF && c != '\n') {
    if (!c || vm->input_used >= INPUT_LIMIT - 1) {
      vm->input_used = start;
      return input_error("Invalid input or line too long");
    }
    vm->input_text[vm->input_used++] = c;
  }
  if (ferror(stdin)) {
    vm->input_used = start;
    return input_error("Input error");
  }
  if (c == EOF && vm->input_used == start) return (Value){ .tags = FAILURE_TAG << 8 };
  if (c == '\n' && vm->input_used > start && vm->input_text[vm->input_used - 1] == '\r') vm->input_used--;
  if (vm->input_used == INPUT_LIMIT) return input_error("Input too long");
  vm->input_text[vm->input_used++] = 0;
  return (Value){ .text = vm->input_text + start };
}

// The verifier proves that every region finds its operands and computes
// the space each call needs.
static void reserve_operands(VM *vm, const FunctionInfo *fn) {
  size_t needed = vm->depth + fn->operands;
  if (needed > vm->stack_capacity) vm->stack = enlarge(vm, vm->stack, &vm->stack_capacity, needed);
}

static Value pop(VM *vm) {
  return vm->stack[--vm->depth];
}

static void push(VM *vm, Value value) {
  vm->stack[vm->depth++] = value;
}

static void push_integer(VM *vm, int64_t value) {
  push(vm, (Value){ .number = value });
}

static void push_boolean(VM *vm, int truth) {
  push(vm, (Value){ .text = truth ? "true" : "false", .number = truth });
}

// A return propagates through nested branches until the caller consumes it.
static int execute(VM *vm, size_t pc, size_t end);

static const char uninitialized[] = "Uninitialized global variable";

// Restore both stack cursors on every exit, including labelled jumps and ?.
// A pattern or loop binding is installed before entering its body.
static int scoped_execute(VM *vm, size_t pc, size_t end, size_t saved) {
  unsigned fields = vm->field_top;
  if (vm->region_depth == MAX_REGIONS) fail(vm, "Call depth exceeded");
  vm->region_depth++;
  int result = execute(vm, pc, end);
  vm->region_depth--;
  vm->frames[vm->call_depth].used = saved;
  vm->field_top = fields;
  return result;
}

static size_t used_slots(const VM *vm) {
  return vm->frames[vm->call_depth].used;
}

static void call(VM *vm, const FunctionInfo *fn, Record *receiver, int indirect) {
  if (vm->call_depth == MAX_CALLS) fail(vm, "Call depth exceeded");
  size_t base = vm->frames[vm->call_depth].base + vm->frames[vm->call_depth].size;
  if (base + fn->slots > vm->slot_capacity)
    vm->slots = enlarge(vm, vm->slots, &vm->slot_capacity, base + fn->slots);
  unsigned bound = receiver != NULL;
  for (unsigned i = fn->parameter_count; i > bound; i--) vm->slots[base + i - 1] = pop(vm);
  if (indirect) pop(vm);
  if (bound) vm->slots[base] = (Value){ .record = receiver };
  vm->frames[++vm->call_depth] = (Frame){ .base = base, .used = fn->parameter_count, .size = fn->slots,
                                       .operands = vm->depth };
  reserve_operands(vm, fn);
  scoped_execute(vm, fn->start, fn->end, 0);
  vm->call_depth--;
}

static int compare(unsigned char op, Value left, Value right) {
  int order = left.text ? strcmp(left.text, right.text) : (left.number > right.number) - (left.number < right.number);
  switch (op) {
    case '=': return order == 0;
    case '~': return order != 0;
    case '<': return order < 0;
    case '>': return order > 0;
    case '[': return order <= 0;
    default: return order >= 0;
  }
}

static void move_slot(VM *vm, unsigned slot, const char *moved) {
  // Dead aliases and bound callbacks must not keep the old root alive.
  const Frame *frame = &vm->frames[vm->call_depth];
  Value *variables = vm->slots + frame->base;
  Record *record = variables[slot].record;
  variables[slot] = (Value){ .text = moved };
  if (!record) return;
  for (size_t i = 0; i < frame->used; i++)
    if (variables[i].record == record) variables[i] = (Value){ .text = moved };
}

static __attribute__((noinline)) void concatenate(VM *vm, unsigned count) {
  // The parts stay on the operand stack while allocation may collect.
  const Value *parts = vm->stack + vm->depth - count;
  char number[24];
  size_t length = 0;
  for (unsigned i = 0; i < count; i++)
    length += parts[i].text ? strlen(parts[i].text)
                            : (size_t)snprintf(number, sizeof number, "%lld", (long long)parts[i].number);
  Record *record = allocate_record(vm, 0, length + 1);
  char *text = (char *)record->fields, *end = text;
  for (unsigned i = 0; i < count; i++) {
    const char *part = parts[i].text;
    if (!part) {
      snprintf(number, sizeof number, "%lld", (long long)parts[i].number);
      part = number;
    }
    size_t size = strlen(part);
    memcpy(end, part, size);
    end += size;
  }
  *end = 0;
  vm->depth -= count;
  push(vm, (Value){ .record = record, .text = text });
}

static Value new_text(VM *vm, const char *text) {
  size_t size = strlen(text) + 1;
  Record *record = allocate_record(vm, 0, size);
  return (Value){ .record = record, .text = memcpy(record->fields, text, size) };
}

// The payload of an error variant that carries a message.
static Value new_error(VM *vm, unsigned variant, const char *message) {
  Value error = new_text(vm, message);
  error.tags = FAILURE_TAG | variant << 8;
  return error;
}

// These run out of line. Their buffers would enlarge every nested region.
#define OUT_OF_LINE __attribute__((noinline))

static OUT_OF_LINE void operate(VM *vm, unsigned type, unsigned char op) {
  Number right = { pop(vm).number }, left = right;
  if (op != '_' && op != '`') left.integer = pop(vm).number;
  if (strchr("=~<>[]", op)) {
    push_boolean(vm, number_compare(type, op, left, right));
    return;
  }
  Number result;
  const char *error = number_operate(type, op, left, right, &result);
  if (error) fail(vm, error);
  push_integer(vm, result.integer);
}

static OUT_OF_LINE void convert(VM *vm, unsigned from, unsigned to) {
  Number value = { pop(vm).number }, result;
  if (number_convert(value, from, to, &result)) {
    push_integer(vm, result.integer);
    return;
  }
  char number[NUMBER_TEXT], message[NUMBER_TEXT + 32];
  number_format(value, from, number);
  snprintf(message, sizeof message, "%s does not fit in %s", number, number_name(to));
  push(vm, new_error(vm, 0, message));
}

static OUT_OF_LINE void format(VM *vm, unsigned type) {
  char text[NUMBER_TEXT];
  int64_t value = pop(vm).number;
  if (type == CHAR) encode_character(value, text);
  else number_format((Number){ value }, type, text);
  push(vm, new_text(vm, text));
}

static size_t count_characters(const char *text, const char *end) {
  size_t count = 0;
  unsigned point;
  for (; end ? text < end : *text != 0; count++) text += decode_character(text, &point);
  return count;
}

// The text starting at a character position, or NULL past the end.
static const char *find_character(const char *text, int64_t index) {
  unsigned point;
  for (; index > 0 && *text; index--) text += decode_character(text, &point);
  return index ? NULL : text;
}

static int is_space(char c) {
  return c == ' ' || (c >= '\t' && c <= '\r');
}

// Copies "size" bytes into a new text. The source must still be reachable.
static Value copy_text(VM *vm, const char *text, size_t size) {
  Record *record = allocate_record(vm, 0, size + 1);
  char *copy = memcpy(record->fields, text, size);
  copy[size] = 0;
  return (Value){ .record = record, .text = copy };
}

static Value replace_text(VM *vm, const char *text, const char *old, const char *new) {
  size_t before = strlen(old), after = strlen(new), matches = 0;
  if (!before) return copy_text(vm, text, strlen(text));
  for (const char *at = text; (at = strstr(at, old)); at += before) matches++;
  size_t size = strlen(text) - matches * before;
  if (after && matches > (SIZE_MAX / 4 - size) / after) fail(vm, "Out of memory");
  size += matches * after;
  Record *record = allocate_record(vm, 0, size + 1);
  char *copy = (char *)record->fields, *end = copy;
  for (const char *at; (at = strstr(text, old)); text = at + before) {
    memcpy(end, text, at - text);
    end = memcpy(end + (at - text), new, after);
    end += after;
  }
  strcpy(end, text);
  return (Value){ .record = record, .text = copy };
}

static Value repeat_text(VM *vm, const char *text, int64_t count) {
  size_t size = strlen(text);
  if (count < 0) fail(vm, "Negative repeat count");
  if (size && (uint64_t)count > SIZE_MAX / 4 / size) fail(vm, "Out of memory");
  if (!size) count = 0;
  Record *record = allocate_record(vm, 0, size * count + 1);
  char *copy = (char *)record->fields;
  for (int64_t i = 0; i < count; i++) memcpy(copy + i * size, text, size);
  copy[size * count] = 0;
  return (Value){ .record = record, .text = copy };
}

static Value text_result(VM *vm, unsigned method, const Value *operands) {
  const char *text = operands[0].text, *other = text_methods[method].count ? operands[1].text : NULL;
  size_t size = strlen(text);
  const Value none = { .tags = FAILURE_TAG };
  switch (method) {
    case TEXT_LENGTH: return (Value){ .number = count_characters(text, NULL) };
    case TEXT_BYTE_LENGTH: return (Value){ .number = size };
    case TEXT_INDEX_OF: {
      const char *found = strstr(text, other);
      return found ? (Value){ .number = count_characters(text, found) } : none;
    }
    case TEXT_SLICE: {
      int64_t start = operands[1].number, stop = operands[2].number;
      if (start < 0 || stop < start) return none;
      const char *first = find_character(text, start);
      const char *last = first ? find_character(first, stop - start) : NULL;
      return last ? copy_text(vm, first, last - first) : none;
    }
    case TEXT_TRIM:
      while (is_space(*text)) text++;
      size = strlen(text);
      while (size && is_space(text[size - 1])) size--;
      return copy_text(vm, text, size);
    case TEXT_REPLACE: return replace_text(vm, text, other, operands[2].text);
    case TEXT_REPEAT: return repeat_text(vm, text, operands[1].number);
    default: {
      Value result = copy_text(vm, text, size);
      char *end = (char *)result.record->fields, letter[CHARACTER_BYTES];
      while (*end) {
        unsigned point;
        size_t length = decode_character(end, &point);
        unsigned changed = change_case(point, method == TEXT_TO_UPPER);
        if (changed != point) memcpy(end, letter, encode_character(changed, letter));
        end += length;
      }
      return result;
    }
  }
}

static OUT_OF_LINE void text_method(VM *vm, unsigned method) {
  unsigned count = text_methods[method].count + 1;
  // Operands stay on the stack because the result can trigger a collection.
  const Value *operands = vm->stack + vm->depth - count;
  const char *text = operands[0].text;
  if (text_methods[method].result == BOOLEAN) {
    const char *other = count > 1 ? operands[1].text : NULL;
    int truth = method == TEXT_IS_EMPTY ? !*text : method == TEXT_CONTAINS ? strstr(text, other) != NULL
              : method == TEXT_STARTS_WITH ? !strncmp(text, other, strlen(other))
              : strlen(text) >= strlen(other) && !strcmp(text + strlen(text) - strlen(other), other);
    vm->depth -= count;
    push_boolean(vm, truth);
    return;
  }
  Value result = text_result(vm, method, operands);
  vm->depth -= count;
  push(vm, result);
}

static OUT_OF_LINE void parse(VM *vm, unsigned type) {
  const char *text = pop(vm).text;
  Number result;
  ParseStatus status = number_parse(text, type, &result);
  if (status == PARSED) {
    push_integer(vm, result.integer);
    return;
  }
  // Quote a short prefix without splitting a UTF-8 character.
  int length = strlen(text) > 40 ? 40 : (int)strlen(text);
  while (length && ((unsigned char)text[length] & 0xC0) == 0x80) length--;
  char message[96];
  snprintf(message, sizeof message, "'%.*s%s' %s %s", length, text, text[length] ? "..." : "",
           status == PARSE_RANGE ? "does not fit in" : "is not a valid", number_name(type));
  push(vm, new_error(vm, status == PARSE_RANGE, message));
}

static int execute(VM *vm, size_t pc, size_t end) {
  // Untrusted bytecode may try to load a moved slot after a branch.
  static const char moved[] = "Moved variable";
  static const char write_failure[] = "Output error";
  const unsigned char *code = vm->code;
  const Program *program = vm->program;
  while (pc < end) {
    *vm->offset = pc;
    unsigned char op = code[pc++];
    switch (op) {
      case 'F': {
        size_t site = pc - 1;
        unsigned count = program->types[read_operand(code, &pc) - FIRST_ENUM].count;
        // Verified local records have primitive fields and only field reads.
        // Their stack index stays in number. The GC sees no heap reference.
        Value result = {0};
        Value *fields;
        if (program->local_sites[site] && reserve_fields(vm, count)) {
          result.number = vm->field_top;
          fields = vm->local_fields + vm->field_top;
          vm->field_top += count;
        } else {
          result.record = allocate_record(vm, count, 0);
          fields = result.record->fields;
        }
        vm->depth -= count;
        for (unsigned i = 0; i < count; i++) fields[read_operand(code, &pc)] = vm->stack[vm->depth + i];
        push(vm, result);
        break;
      }
      case 'w': {
        Value value = pop(vm);
        Value owner = pop(vm);
        owner.record->fields[read_operand(code, &pc)] = value;
        break;
      }
      case 'f': {
        Value value = pop(vm);
        unsigned index = read_operand(code, &pc);
        push(vm, value.record ? value.record->fields[index] : vm->local_fields[value.number + index]);
        break;
      }
      case 'Z': {
        const TypeInfo *type = &program->types[read_operand(code, &pc) - FIRST_ENUM];
        unsigned tag = read_operand(code, &pc);
        Value value = type->members[tag] ? pop(vm) : (Value){0};
        value.tags = (value.tags << 8) | tag;
        push(vm, value);
        break;
      }
      case 'M': {
        const TypeInfo *type = &program->types[read_operand(code, &pc) - FIRST_ENUM];
        Value method = { .number = type->function };
        if (type->bound) method.record = pop(vm).record;
        push(vm, method);
        break;
      }
      case 'C':
      case 'k': {
        unsigned operand = read_operand(code, &pc);
        Value method = op == 'k' ? vm->stack[vm->depth - operand - 1] : (Value){ .number = operand };
        call(vm, &program->functions[method.number], method.record, op == 'k');
        break;
      }
      case 'U': {
        Value result = pop(vm);
        vm->depth = vm->frames[vm->call_depth].operands;
        push(vm, result);
        return RETURNED;
      }
      case 'K':
      case 'A':
        vm->remaining_loops = read_operand(code, &pc);
        return op == 'K' ? BROKEN : CONTINUED;
      case 'J':
        if (!pop(vm).number) return BROKEN;
        break;
      case 'P':
      case 'G':
      case 'H': {
        unsigned slot = 0;
        int64_t index = 0, last = 0, bias = 0;
        int running = 1;
        if (op != 'P') {
          // Flipping the top bit orders u64 values like signed ones.
          bias = read_operand(code, &pc) == U64 ? INT64_MIN : 0;
          slot = read_operand(code, &pc);
          last = pop(vm).number ^ bias;
          index = pop(vm).number ^ bias;
          running = op == 'H' ? index <= last : index < last;
          last -= op == 'G' && running;
        }
        size_t size = read_operand(code, &pc);
        size_t saved = used_slots(vm);
        while (running) {
          if (op != 'P') {
            store(vm, slot, (Value){ .number = index ^ bias });
            // Stop before the counter can overflow.
            running = index != last;
            if (running) index++;
          }
          size_t depth = vm->depth;
          int exit_kind = scoped_execute(vm, pc, pc + size, saved);
          if (exit_kind == RETURNED) return RETURNED;
          vm->depth = depth;
          if (vm->remaining_loops) {
            vm->remaining_loops--;
            return exit_kind;
          }
          if (exit_kind == BROKEN) break;
        }
        pc += size;
        break;
      }
      case 'X': {
        int bytes = read_operand(code, &pc) == U8;
        unsigned slot = read_operand(code, &pc);
        size_t size = read_operand(code, &pc);
        size_t saved = used_slots(vm), depth = vm->depth;
        // The operand keeps the text alive while the body runs.
        const char *text = vm->stack[depth - 1].text;
        while (*text) {
          unsigned point = (unsigned char)*text;
          text += bytes ? 1 : decode_character(text, &point);
          store(vm, slot, (Value){ .number = point });
          int exit_kind = scoped_execute(vm, pc, pc + size, saved);
          if (exit_kind == RETURNED) return RETURNED;
          vm->depth = depth;
          if (vm->remaining_loops) {
            vm->remaining_loops--;
            return exit_kind;
          }
          if (exit_kind == BROKEN) break;
        }
        vm->depth = depth - 1;
        pc += size;
        break;
      }
      case 'O': {
        unsigned method = read_operand(code, &pc);
        read_operand(code, &pc);
        text_method(vm, method);
        break;
      }
      case 'j': {
        Value value = pop(vm);
        unsigned tag = value.tags & 255;
        value.tags >>= 8;
        read_operand(code, &pc);  // The result type is used only by the verifier.
        size_t size = read_operand(code, &pc);
        size_t next = pc + size;
        while (pc < next) {
          unsigned candidate = read_operand(code, &pc);
          unsigned binding = read_operand(code, &pc);
          size_t body = read_operand(code, &pc);
          if (candidate == tag) {
            size_t saved = used_slots(vm);
            if (binding) store(vm, binding - 1, value);
            int exit_kind = scoped_execute(vm, pc, pc + body, saved);
            if (exit_kind != FALLTHROUGH) return exit_kind;
            break;
          }
          pc += body;
        }
        pc = next;
        break;
      }
      case 'I':
      case 'm': {
        Value condition = pop(vm);
        int matched = condition.number != 0;
        size_t saved = used_slots(vm);
        if (op == 'm') {
          matched = (condition.tags & 255) == read_operand(code, &pc);
          condition.tags >>= 8;
          unsigned binding = read_operand(code, &pc);
          if (binding && matched) store(vm, binding - 1, condition);
        }
        size_t size = read_operand(code, &pc);
        size_t start = pc, stop = pc += size;
        size = read_operand(code, &pc);
        if (!matched) {
          start = pc;
          stop = pc + size;
        }
        pc += size;
        int exit_kind = scoped_execute(vm, start, stop, saved);
        if (exit_kind != FALLTHROUGH) return exit_kind;
        break;
      }
      case 'T':
      case 'B':
        push_boolean(vm, op == 'T');
        break;
      case 'N':
        push_integer(vm, zigzag(read_raw(code, &pc)));
        break;
      case 'i':
        read_operand(code, &pc);
        push_integer(vm, zigzag(read_raw(code, &pc)));
        break;
      case 'R':
        read_operand(code, &pc);
        push_integer(vm, read_bits(code, &pc));
        break;
      case 'x': {
        unsigned type = read_operand(code, &pc);
        operate(vm, type, code[pc++]);
        break;
      }
      case 'v':
      case 'Y': {
        unsigned from = read_operand(code, &pc), to = read_operand(code, &pc);
        convert(vm, from, op == 'v' ? to : program->types[to - FIRST_ENUM].members[SUCCESS_TAG]);
        break;
      }
      case 'y': {
        read_operand(code, &pc);
        unsigned to = read_operand(code, &pc);
        push_integer(vm, number_wrap((Number){ pop(vm).number }, to).integer);
        break;
      }
      case 'p':
        parse(vm, program->types[read_operand(code, &pc) - FIRST_ENUM].members[SUCCESS_TAG]);
        break;
      case 'e':
        format(vm, read_operand(code, &pc));
        break;
      case 'S':
        push(vm, (Value){ .text = (const char *)code + pc });
        pc += strlen((const char *)code + pc) + 1;
        break;
      case 'r':
        push(vm, read_line(vm));
        break;
      case 'u':
      case '?':
      case 'c': {
        Value value = pop(vm);
        int failed = (value.tags & 255) == FAILURE_TAG;
        if (op == '?' && failed) {
          vm->depth = vm->frames[vm->call_depth].operands;
          push(vm, value);
          return RETURNED;
        }
        value.tags >>= 8;
        if (op == 'c') {
          unsigned binding = read_operand(code, &pc);
          size_t size = read_operand(code, &pc);
          size_t body = pc;
          pc += size;
          if (failed) {
            size_t saved = used_slots(vm);
            if (binding) store(vm, binding - 1, value);
            int exit_kind = scoped_execute(vm, body, pc, saved);
            if (exit_kind != FALLTHROUGH) return exit_kind;
            break;
          }
        } else if (failed) {
          fail(vm, value.text ? value.text : "Expected a success value");
        }
        push(vm, value);
        break;
      }
      case 'V':
        store(vm, read_operand(code, &pc), pop(vm));
        break;
      case 'L':
      case 't': {
        unsigned slot = read_operand(code, &pc);
        Value value = vm->slots[vm->frames[vm->call_depth].base + slot];
        if (value.text == moved) fail(vm, moved);
        push(vm, value);
        if (op == 't') move_slot(vm, slot, moved);
        break;
      }
      case 'W':
      case 'E': {
        FILE *out = op == 'E' ? stderr : stdout;
        Value value = pop(vm);
        int result = value.text ? fprintf(out, "%s\n", value.text)
                                : fprintf(out, "%lld\n", (long long)value.number);
        Value written = {0};
        if (result < 0 || fflush(out)) {
          // Err(IoError.Write(message))
          written.text = write_failure;
          written.tags = FAILURE_TAG | 1 << 8;
        }
        push(vm, written);
        break;
      }
      case 's':
        vm->slots[vm->frames[vm->call_depth].base + read_operand(code, &pc)] = pop(vm);
        break;
      case 'g': {
        Value value = vm->globals[read_operand(code, &pc)];
        if (value.text == uninitialized) fail(vm, uninitialized);
        push(vm, value);
        break;
      }
      case 'h':
        vm->globals[read_operand(code, &pc)] = pop(vm);
        break;
      case 'n':
        push(vm, (Value){0});
        break;
      case 'D':
        vm->depth--;
        break;
      case '$':
        concatenate(vm, read_operand(code, &pc));
        break;
      case 'a':
      case 'o': {
        size_t size = read_operand(code, &pc);
        Value left = pop(vm);
        size_t start = pc;
        pc += size;
        if ((op == 'a') != (left.number != 0)) {
          push(vm, left);
          break;
        }
        int exit_kind = scoped_execute(vm, start, pc, used_slots(vm));
        if (exit_kind != FALLTHROUGH) return exit_kind;
        break;
      }
      case '!':
        push_boolean(vm, !pop(vm).number);
        break;
      case '+':
      case '-':
      case '*': {
        int64_t right = pop(vm).number, left = pop(vm).number, result;
        int failed = op == '+' ? __builtin_add_overflow(left, right, &result)
                   : op == '-' ? __builtin_sub_overflow(left, right, &result)
                               : __builtin_mul_overflow(left, right, &result);
        if (failed) fail(vm, "Integer overflow");
        push_integer(vm, result);
        break;
      }
      case '/': case '%': case '_': case '&': case '|': case '^': case '`': case '{': case '}':
        operate(vm, INTEGER, op);
        break;
      default: {
        // The verifier leaves only comparisons here.
        Value right = pop(vm);
        Value left = pop(vm);
        push_boolean(vm, compare(op, left, right));
      }
    }
  }
  return FALLTHROUGH;
}

const char *run(const Program *program, size_t *offset) {
  VM *vm = calloc(1, sizeof *vm);
  if (!vm) return "Out of memory";
  vm->program = program;
  vm->code = program->code;
  vm->offset = offset;
  vm->field_budget = INITIAL_FIELD_BUDGET;
  if (!setjmp(vm->abort_run)) {
    vm->globals = calloc(program->global_count + 1, sizeof(Value));
    if (!vm->globals) fail(vm, "Out of memory");
    for (size_t i = 0; i < program->global_count; i++) vm->globals[i].text = uninitialized;
    vm->slots = enlarge(vm, NULL, &vm->slot_capacity, program->main.slots);
    reserve_operands(vm, &program->main);
    vm->frames[0].size = program->main.slots;
    execute(vm, program->main.start, program->main.end);
  }
  // The message can belong to a record or to the input buffer.
  static char failure[INPUT_LIMIT];
  int failed = vm->failure != NULL;
  if (failed) snprintf(failure, sizeof failure, "%s", vm->failure);
  release_records(vm);
  free(vm->stack);
  free(vm->slots);
  free(vm->globals);
  free(vm->local_fields);
  free(vm);
  return failed ? failure : NULL;
}
