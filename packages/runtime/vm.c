#include "vm.h"
#include "bytecode/number.h"
#include "bytecode/text.h"
#include "bytecode/list.h"
#include "bytecode/native.h"
#include <limits.h>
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
  unsigned char marked;
  unsigned char list;  // A List follows instead of fields.
  size_t cost;
  Value fields[];
};

// Arrays use the same storage and never change their length.
typedef struct {
  Value *items;
  size_t length, capacity;
} List;

static List *record_list(Record *record) {
  return (void *)record->fields;
}

static List *list_of(const Value *value) {
  return record_list(value->record);
}

enum { INITIAL_FIELD_BUDGET = 4096 };
// Stack addresses are indices, so growing the backing store cannot
// invalidate a caller's field references. Bound the reserve per VM run.
enum { MAX_LOCAL_FIELDS = 32768 };
enum { LINE_LIMIT = 1 << 26, MESSAGE_LIMIT = 4096 };
// Nested regions run on the C stack. This also bounds recursion.
enum { MAX_REGIONS = 10000 };

typedef struct {
  // Only initialized slots in active scopes are GC roots.
  size_t base, used, size;
  size_t operands;
  size_t caller;  // Offset of the call.
} Frame;

typedef struct {
  const Program *program;
  const unsigned char *code;
  Trace *trace;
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
  char *line;  // The last one from the input.
  size_t line_capacity;
  jmp_buf *abort_run;
  const char *failure, *detail;
  unsigned test, test_case;
  // Text printed inside assert.prints, which can be nested.
  char *output;
  size_t output_size, output_capacity;
  unsigned capturing;
} VM;

volatile sig_atomic_t interrupted;

static _Noreturn void fail(VM *vm, const char *message) {
  vm->failure = message;
  longjmp(*vm->abort_run, 1);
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

static void release(Record *record) {
  if (record->list) free(record_list(record)->items);
  free(record);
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
    if (!record->list) continue;
    const List *list = record_list(record);
    for (size_t i = 0; i < list->length; i++) mark(&pending, list->items[i].record);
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
      release(record);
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

static void resize(VM *vm, Record *record, size_t capacity) {
  List *list = record_list(record);
  if (capacity > SIZE_MAX / 4 / sizeof(Value)) fail(vm, "Out of memory");
  Value *items = realloc(list->items, capacity * sizeof(Value));
  if (!items) fail(vm, "Out of memory");
  list->items = items;
  vm->live_fields += capacity - list->capacity;
  record->cost += capacity - list->capacity;
  list->capacity = capacity;
}

// The new list becomes reachable before the next allocation.
static Value new_list(VM *vm, size_t capacity) {
  Record *record = allocate_record(vm, 0, sizeof(List));
  *record_list(record) = (List){0};
  record->list = 1;
  if (capacity) resize(vm, record, capacity);
  return (Value){ .record = record };
}

// The list must still be on the operand stack.
static void reserve_items(VM *vm, const Value *value, size_t extra) {
  List *list = list_of(value);
  if (extra <= list->capacity - list->length) return;
  if (vm->live_fields > vm->field_budget) collect(vm);
  size_t capacity = list->capacity * 2;
  if (capacity < list->length + extra) capacity = list->length + extra;
  resize(vm, value->record, capacity < 4 ? 4 : capacity);
}

static void release_records(VM *vm) {
  while (vm->records) {
    Record *next = vm->records->next;
    release(vm->records);
    vm->records = next;
  }
  vm->live_fields = 0;
}

static Value input_error(const char *message) {
  return (Value){ .tags = FAILURE_TAG, .text = message };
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
  if (__builtin_expect(interrupted, 0)) fail(vm, "Interrupted");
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

static void append_output(VM *vm, const char *text, size_t length) {
  size_t needed = vm->output_size + length;
  if (needed > vm->output_capacity) {
    size_t capacity = needed * 2;
    char *larger = realloc(vm->output, capacity);
    if (!larger) fail(vm, "Out of memory");
    vm->output = larger;
    vm->output_capacity = capacity;
  }
  memcpy(vm->output + vm->output_size, text, length);
  vm->output_size = needed;
}

static __attribute__((noinline)) void capture_line(VM *vm, Value value) {
  char number[24];
  if (!value.text) snprintf(number, sizeof number, "%lld", (long long)value.number);
  const char *text = value.text ? value.text : number;
  append_output(vm, text, strlen(text));
  append_output(vm, "\n", 1);
}

static Value new_text(VM *vm, const char *text);

// Leaves on the stack the text that the region prints.
static __attribute__((noinline)) int capture_output(VM *vm, size_t pc, size_t end) {
  size_t start = vm->output_size;
  vm->capturing++;
  int result = scoped_execute(vm, pc, end, used_slots(vm));
  vm->capturing--;
  if (result == FALLTHROUGH) {
    append_output(vm, "", 1);
    push(vm, new_text(vm, vm->output + start));
  }
  vm->output_size = start;
  return result;
}

// Runs a region that must stop with an error that contains the text on the
// stack, and continues after it.
static __attribute__((noinline)) int expect_stop(VM *vm, Expectation kind, size_t pc, size_t end) {
  static char detail[1024];
  jmp_buf here, *outer = vm->abort_run;
  size_t depth = vm->depth, used = used_slots(vm), output = vm->output_size, offset = vm->trace->offset;
  unsigned calls = vm->call_depth, regions = vm->region_depth, fields = vm->field_top, capturing = vm->capturing;
  const char *expected = vm->stack[depth - 1].text;
  vm->abort_run = &here;
  if (!setjmp(here)) {
    int result = scoped_execute(vm, pc, end, used);
    vm->abort_run = outer;
    if (result != FALLTHROUGH) return result;
    vm->trace->offset = offset;
    snprintf(detail, sizeof detail, "%s%s%s", *expected ? "  expected: \"" : "", expected, *expected ? "\"" : "");
    vm->detail = detail;
    fail(vm, kind == EXPECT_ERROR ? "it returned a value instead of an error" : "it did not stop");
  }
  vm->abort_run = outer;
  // A failed assert, the end of the test and an interruption go through.
  if (!vm->failure || vm->detail || interrupted) longjmp(*outer, 1);
  vm->call_depth = calls;
  vm->region_depth = regions;
  vm->field_top = fields;
  vm->frames[calls].used = used;
  vm->depth = depth;
  vm->capturing = capturing;
  vm->output_size = output;
  vm->trace->offset = offset;
  if (!strstr(vm->failure, expected)) {
    snprintf(detail, sizeof detail, "  expected: \"%s\"\n  actual:   \"%s\"", expected, vm->failure);
    vm->detail = detail;
    fail(vm, kind == EXPECT_ERROR ? "it returned another error" : "it stopped with another error");
  }
  vm->failure = NULL;
  vm->depth--;
  return FALLTHROUGH;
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
                                       .operands = vm->depth, .caller = vm->trace->offset };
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

// Puts the last values of the operand stack in another order.
static __attribute__((noinline)) size_t arrange(VM *vm, const unsigned char *code, size_t pc) {
  unsigned count = read_operand(code, &pc);
  Value *values = vm->stack + vm->depth - count, source[255];
  memcpy(source, values, count * sizeof *values);
  for (unsigned i = 0; i < count; i++) values[i] = source[read_operand(code, &pc)];
  return pc;
}

// Mixes a value into a hash. Equal values give the same result, which is never
// negative.
static int64_t hash_value(uint64_t hash, unsigned type, Value value) {
  if (type == TEXT) {
    for (const unsigned char *byte = (const unsigned char *)value.text; *byte; byte++) hash = (hash ^ *byte) * 0x100000001b3u;
  } else {
    // -0.0 is equal to 0.0, but has other bits.
    hash ^= is_float(type) && (uint64_t)value.number << 1 == 0 ? 0 : (uint64_t)value.number;
  }
  hash = (hash ^ hash >> 32) * 0x9e3779b97f4a7c15u;
  hash = (hash ^ hash >> 29) * 0xbf58476d1ce4e5b9u;
  return (int64_t)((hash ^ hash >> 32) & INT64_MAX);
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

static Value read_line(VM *vm) {
  size_t length = 0;
  int c;
  while ((c = getchar()) != EOF && c != '\n') {
    if (!c || length == LINE_LIMIT) return input_error("Invalid input or line too long");
    if (length + 1 >= vm->line_capacity) {
      size_t capacity = vm->line_capacity ? vm->line_capacity * 2 : 256;
      char *larger = realloc(vm->line, capacity);
      if (!larger) fail(vm, "Out of memory");
      vm->line = larger;
      vm->line_capacity = capacity;
    }
    vm->line[length++] = c;
  }
  if (ferror(stdin)) return input_error("Input error");
  if (c == EOF && !length) return (Value){ .tags = FAILURE_TAG << 8 };
  if (!length) return new_text(vm, "");
  if (c == '\n' && vm->line[length - 1] == '\r') length--;
  vm->line[length] = 0;
  return new_text(vm, vm->line);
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

static void list_text(VM *vm, unsigned method, const Value *operands) {
  const char *text = operands[0].text;
  Value result = new_list(vm, method == TEXT_BYTES ? strlen(text) : method == TEXT_CHARS ? count_characters(text, NULL) : 1);
  push(vm, result);  // Keep it alive while its elements are created.
  List *list = list_of(&result);
  if (method == TEXT_SPLIT) {
    // Splitting by an empty text returns the whole text.
    const char *separator = operands[1].text;
    size_t size = strlen(separator);
    for (const char *end; text; text = end ? end + size : NULL) {
      end = size ? strstr(text, separator) : NULL;
      Value part = copy_text(vm, text, end ? (size_t)(end - text) : strlen(text));
      push(vm, part);
      reserve_items(vm, &result, 1);
      list->items[list->length++] = pop(vm);
    }
  } else {
    while (*text) {
      unsigned point = (unsigned char)*text;
      text += method == TEXT_BYTES ? 1 : decode_character(text, &point);
      list->items[list->length++] = (Value){ .number = point };
    }
  }
  result = pop(vm);
  vm->depth -= text_methods[method].count + 1;
  push(vm, result);
}

static OUT_OF_LINE void text_method(VM *vm, unsigned method) {
  unsigned count = text_methods[method].count + 1;
  // Operands stay on the stack because the result can trigger a collection.
  const Value *operands = vm->stack + vm->depth - count;
  const char *text = operands[0].text;
  if (text_methods[method].wrapper == LISTED) {
    list_text(vm, method, operands);
    return;
  }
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

static void describe_position(char message[96], int64_t index, size_t length) {
  snprintf(message, 96, "Position %lld does not exist, the length is %zu", (long long)index, length);
}

static _Noreturn void fail_position(VM *vm, int64_t index, size_t length) {
  char message[96];
  describe_position(message, index, length);
  fail(vm, new_text(vm, message).text);
}

static int compare_integers(const void *left, const void *right) {
  int64_t a = ((const Value *)left)->number, b = ((const Value *)right)->number;
  return (a > b) - (a < b);
}

static int compare_unsigned(const void *left, const void *right) {
  uint64_t a = ((const Value *)left)->number, b = ((const Value *)right)->number;
  return (a > b) - (a < b);
}

// NaN goes last because every comparison with it is false.
static int compare_reals(const void *left, const void *right) {
  double a = (Number){ ((const Value *)left)->number }.real, b = (Number){ ((const Value *)right)->number }.real;
  if (a != a || b != b) return (a != a) - (b != b);
  return (a > b) - (a < b);
}

static int compare_texts(const void *left, const void *right) {
  return strcmp(((const Value *)left)->text, ((const Value *)right)->text);
}

static void sort(List *list, unsigned type) {
  int (*order)(const void *, const void *) = type == TEXT ? compare_texts : type == U64 ? compare_unsigned
                                           : is_float(type) ? compare_reals : compare_integers;
  if (list->length) qsort(list->items, list->length, sizeof(Value), order);
}

static int64_t find_item(const List *list, unsigned type, Value value) {
  for (size_t i = 0; i < list->length; i++) {
    const Value *item = &list->items[i];
    int equal = type == TEXT ? !strcmp(item->text, value.text)
                             : number_compare(type, '=', (Number){ item->number }, (Number){ value.number });
    if (equal) return i;
  }
  return -1;
}

static Value join(VM *vm, const List *list, unsigned type, const char *separator) {
  size_t gap = strlen(separator), size = 1;
  char letter[CHARACTER_BYTES];
  for (size_t i = 0; i < list->length; i++) {
    const Value *item = &list->items[i];
    size_t part = (type == TEXT ? strlen(item->text) : encode_character(item->number, letter)) + (i ? gap : 0);
    if (part > SIZE_MAX / 4 - size) fail(vm, "Out of memory");
    size += part;
  }
  Record *record = allocate_record(vm, 0, size);
  char *copy = (char *)record->fields, *end = copy;
  for (size_t i = 0; i < list->length; i++) {
    const Value *item = &list->items[i];
    const char *part = item->text;
    if (type == CHAR) {
      encode_character(item->number, letter);
      part = letter;
    }
    if (i) end = (char *)memcpy(end, separator, gap) + gap;
    size_t length = strlen(part);
    end = (char *)memcpy(end, part, length) + length;
  }
  *end = 0;
  return (Value){ .record = record, .text = copy };
}

static Value copy_items(VM *vm, const List *list, size_t start, size_t count) {
  Value result = new_list(vm, count);
  List *copy = list_of(&result);
  if (count) memcpy(copy->items, list->items + start, count * sizeof(Value));
  copy->length = count;
  return result;
}

static Value take_item(List *list, size_t index) {
  Value value = list->items[index];
  memmove(list->items + index, list->items + index + 1, (--list->length - index) * sizeof(Value));
  value.tags <<= 8;
  return value;
}

static void insert_item(VM *vm, const Value *owner, size_t index, Value value) {
  reserve_items(vm, owner, 1);
  List *list = list_of(owner);
  memmove(list->items + index + 1, list->items + index, (list->length++ - index) * sizeof(Value));
  list->items[index] = value;
}

static Value list_result(VM *vm, unsigned method, unsigned type, const Value *operands) {
  const Value none = { .tags = FAILURE_TAG }, empty = {0};
  List *list = list_of(operands);
  size_t length = list->length;
  int64_t index = list_methods[method].parameters[0] == 'i' ? operands[1].number : 0;
  switch (method) {
    case LIST_LENGTH: return (Value){ .number = length };
    case LIST_CAPACITY: return (Value){ .number = list->capacity };
    case LIST_RESERVE:
      if (index < 0) fail(vm, "Negative length");
      reserve_items(vm, operands, index);
      return empty;
    case LIST_PUSH:
      insert_item(vm, operands, length, operands[1]);
      return empty;
    case LIST_INSERT:
      if (index < 0 || (uint64_t)index > length) fail_position(vm, index, length);
      insert_item(vm, operands, index, operands[2]);
      return empty;
    case LIST_EXTEND: {
      // The other list can be this one, so read it after growing.
      size_t extra = list_of(&operands[1])->length;
      reserve_items(vm, operands, extra);
      if (extra) memcpy(list->items + length, list_of(&operands[1])->items, extra * sizeof(Value));
      list->length += extra;
      return empty;
    }
    case LIST_POP: return length ? take_item(list, length - 1) : none;
    case LIST_REMOVE: return index >= 0 && (uint64_t)index < length ? take_item(list, index) : none;
    case LIST_CLEAR:
      list->length = 0;
      return empty;
    case LIST_INDEX_OF: {
      int64_t found = find_item(list, type, operands[1]);
      return found < 0 ? none : (Value){ .number = found };
    }
    case LIST_FIRST:
    case LIST_LAST: {
      if (!length) return none;
      Value value = list->items[method == LIST_FIRST ? 0 : length - 1];
      value.tags <<= 8;
      return value;
    }
    case LIST_SORT:
      sort(list, type);
      return empty;
    case LIST_REVERSE:
      for (size_t i = 0; i < length / 2; i++) {
        Value value = list->items[i];
        list->items[i] = list->items[length - 1 - i];
        list->items[length - 1 - i] = value;
      }
      return empty;
    case LIST_CLONE: return copy_items(vm, list, 0, length);
    case LIST_SLICE: {
      int64_t stop = operands[2].number;
      if (index < 0 || stop < index || (uint64_t)stop > length) return none;
      return copy_items(vm, list, index, stop - index);
    }
    case LIST_SET: {
      if (index >= 0 && (uint64_t)index < length) {
        list->items[index] = operands[2];
        return empty;
      }
      char message[96];
      describe_position(message, index, length);
      return new_error(vm, 0, message);
    }
    default: return join(vm, list, type, operands[1].text);
  }
}

static OUT_OF_LINE void list_method(VM *vm, unsigned method, unsigned type) {
  const char *parameters = list_methods[method].parameters;
  unsigned count = strlen(parameters) + 1;
  // Operands stay on the stack because the result can trigger a collection.
  const Value *operands = vm->stack + vm->depth - count;
  int truth = method == LIST_IS_EMPTY ? !list_of(operands)->length
            : method == LIST_CONTAINS && find_item(list_of(operands), type, operands[1]) >= 0;
  Value result = {0};
  if (list_methods[method].result != 'b') result = list_result(vm, method, type, operands);
  vm->depth -= count;
  if (list_methods[method].result == 'b') push_boolean(vm, truth);
  else push(vm, result);
}

static OUT_OF_LINE void call_native(VM *vm, const Native *native) {
  Number arguments[MAX_NATIVE_PARAMETERS];
  unsigned count = native_count(native);
  for (unsigned i = count; i; i--) arguments[i - 1].integer = pop(vm).number;
  push(vm, (Value){ .number = native->call(arguments).integer });
}

static OUT_OF_LINE void make_list(VM *vm, unsigned count) {
  Value result = new_list(vm, count);
  List *list = list_of(&result);
  vm->depth -= count;
  if (count) memcpy(list->items, vm->stack + vm->depth, count * sizeof(Value));
  list->length = count;
  push(vm, result);
}

static OUT_OF_LINE void fill_list(VM *vm, unsigned length) {
  int64_t count = vm->stack[vm->depth - 1].number;
  if (count < 0) fail(vm, "Negative length");
  if (length && count != length) fail(vm, "Wrong array length");
  Value result = new_list(vm, count);
  List *list = list_of(&result);
  vm->depth -= 2;
  for (int64_t i = 0; i < count; i++) list->items[i] = vm->stack[vm->depth];
  list->length = count;
  push(vm, result);
}

// The address of the element below "above" operands, or NULL.
static Value *find_element(VM *vm, unsigned above) {
  const Value *operands = vm->stack + vm->depth - above - 2;
  const List *list = list_of(operands);
  uint64_t index = operands[1].number;
  return index < list->length ? &list->items[index] : NULL;
}

static Value *require_element(VM *vm, unsigned above) {
  Value *item = find_element(vm, above);
  const Value *operands = vm->stack + vm->depth - above - 2;
  if (!item) fail_position(vm, operands[1].number, list_of(operands)->length);
  return item;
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
    vm->trace->offset = pc;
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
      case 'z': {
        const TypeInfo *type = &program->types[read_operand(code, &pc) - FIRST_ENUM];
        Value function = { .number = read_operand(code, &pc) };
        if (program->functions[function.number].parameter_count == type->count) function.record = pop(vm).record;
        push(vm, function);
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
      case '0': {
        const Native *native = program->natives[read_operand(code, &pc)];
        size_t size = read_operand(code, &pc);
        pc += size;
        call_native(vm, native);
        break;
      }
      case '#': {
        read_operand(code, &pc);
        make_list(vm, read_operand(code, &pc));
        break;
      }
      case '"':
        fill_list(vm, program->types[read_operand(code, &pc) - FIRST_ENUM].length);
        break;
      case '@': {
        unsigned method = read_operand(code, &pc), type = read_operand(code, &pc);
        read_operand(code, &pc);
        list_method(vm, method, type);
        break;
      }
      case '(': {
        read_operand(code, &pc);
        const Value *item = find_element(vm, 0);
        Value value = item ? *item : (Value){ .tags = FAILURE_TAG };
        if (item) value.tags <<= 8;
        vm->depth -= 2;
        push(vm, value);
        break;
      }
      case ')': {
        Value value = *require_element(vm, 0);
        vm->depth -= 2;
        push(vm, value);
        break;
      }
      case '\\':
        push(vm, *require_element(vm, 0));
        break;
      case ';':
        *require_element(vm, 1) = vm->stack[vm->depth - 1];
        vm->depth -= 3;
        break;
      case '2':
        push(vm, vm->stack[vm->depth - 1]);
        break;
      case ':': {
        unsigned slot = read_operand(code, &pc);
        size_t size = read_operand(code, &pc);
        size_t saved = used_slots(vm), depth = vm->depth;
        // The operand keeps the list alive. Elements added by the body are
        // not visited, and the loop ends early if the list becomes shorter.
        const List *list = list_of(&vm->stack[depth - 1]);
        size_t length = list->length;
        for (size_t i = 0; i < length && i < list->length; i++) {
          store(vm, slot, list->items[i]);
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
          if (candidate == tag || candidate == MAX_MEMBERS) {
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
      case '.': {
        Value value = pop(vm);
        read_operand(code, &pc);
        unsigned slot = read_operand(code, &pc) - 1;
        size_t size = read_operand(code, &pc);
        size_t next = pc + size, saved = used_slots(vm);
        for (;;) {
          size_t test = read_operand(code, &pc);
          int matched = 1;
          store(vm, slot, value);
          if (test) {
            scoped_execute(vm, pc, pc + test, saved);
            matched = pop(vm).number != 0;
            pc += test;
            if (matched) store(vm, slot, value);
          }
          size_t body = read_operand(code, &pc);
          if (matched) {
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
      case 'd':
        pc = arrange(vm, code, pc);
        break;
      case 'q': {
        unsigned type = read_operand(code, &pc);
        Value value = pop(vm);
        push_integer(vm, hash_value(pop(vm).number, type, value));
        break;
      }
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
      case '1':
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
          fail(vm, op == '1' ? "Expected a value but found None" : value.text ? value.text
                                                                               : "Expected Ok but found an error");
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
        if (op == 'W' && vm->capturing) {
          capture_line(vm, value);
          push(vm, (Value){0});
          break;
        }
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
      case '3': {
        unsigned first = read_operand(code, &pc), end_test = read_operand(code, &pc);
        push_boolean(vm, vm->test >= first && vm->test < end_test);
        break;
      }
      case '4':
        vm->trace->event = code[pc++];
        if (vm->trace->event != TEST_STARTED) longjmp(*vm->abort_run, 1);
        break;
      case '5':
        vm->detail = pop(vm).text;
        fail(vm, pop(vm).text);
      case '8': {
        unsigned kind = code[pc++];
        size_t size = read_operand(code, &pc);
        int exit_kind = expect_stop(vm, kind, pc, pc + size);
        if (exit_kind != FALLTHROUGH) return exit_kind;
        pc += size;
        break;
      }
      case '9': {
        size_t size = read_operand(code, &pc);
        int exit_kind = capture_output(vm, pc, pc + size);
        if (exit_kind != FALLTHROUGH) return exit_kind;
        pc += size;
        break;
      }
      case '6':
        push_boolean(vm, vm->test_case-- == 0);
        break;
      case '7':
        snprintf(vm->trace->title, sizeof vm->trace->title, "%s", pop(vm).text);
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

const char *run(const Program *program, Trace *trace) {
  return run_test(program, UINT_MAX, 0, trace);
}

const char *run_test(const Program *program, unsigned test, unsigned number, Trace *trace) {
  VM *vm = calloc(1, sizeof *vm);
  if (!vm) return "Out of memory";
  vm->program = program;
  vm->code = program->code;
  *trace = (Trace){0};
  vm->trace = trace;
  vm->test = test;
  vm->test_case = number;
  vm->field_budget = INITIAL_FIELD_BUDGET;
  jmp_buf abort_run;
  vm->abort_run = &abort_run;
  if (!setjmp(abort_run)) {
    vm->globals = calloc(program->global_count + 1, sizeof(Value));
    if (!vm->globals) fail(vm, "Out of memory");
    for (size_t i = 0; i < program->global_count; i++) vm->globals[i].text = uninitialized;
    vm->slots = enlarge(vm, NULL, &vm->slot_capacity, program->main.slots);
    reserve_operands(vm, &program->main);
    vm->frames[0].size = program->main.slots;
    execute(vm, program->main.start, program->main.end);
  }
  // The message can belong to a record.
  static char failure[MESSAGE_LIMIT], detail[MESSAGE_LIMIT];
  int failed = vm->failure != NULL;
  trace->call_count = vm->call_depth;
  for (unsigned i = 0; i < MAX_TRACE && i < vm->call_depth; i++) trace->calls[i] = vm->frames[vm->call_depth - i].caller;
  if (failed) snprintf(failure, sizeof failure, "%s", vm->failure);
  if (vm->detail) {
    snprintf(detail, sizeof detail, "%s", vm->detail);
    trace->detail = detail;
  }
  release_records(vm);
  free(vm->stack);
  free(vm->slots);
  free(vm->globals);
  free(vm->local_fields);
  free(vm->output);
  free(vm->line);
  free(vm);
  return failed ? failure : NULL;
}
