#include "vm.h"
#include <setjmp.h>
#include <stdlib.h>
#include <string.h>

typedef struct Record Record;

typedef struct {
  // The least significant byte holds the outermost variant.
  uint64_t tags;
  int32_t number;
  Record *record;
  const char *text;
} Value;

struct Record {
  Record *next;
  Record *pending;
  unsigned count;
  int marked;
  Value fields[];
};

enum { INITIAL_FIELD_BUDGET = 4096 };
static Record *records;
static size_t live_fields, field_budget;
static Value stack[LIMIT];
static Value frames[MAX_CALLS + 1][SLOTS];
// Only initialized slots in active scopes are GC roots.
static unsigned used_slots[MAX_CALLS + 1];
static const unsigned char *local_sites;
// Stack addresses are indices, so growing the backing store cannot
// invalidate a caller's field references. Bound the reserve per VM run.
enum { MAX_LOCAL_FIELDS = (MAX_CALLS + 1) * SLOTS };
static Value *local_fields;
static unsigned field_top, field_capacity;

static int reserve_fields(unsigned count) {
  unsigned needed = field_top + count;
  if (needed <= field_capacity) return 1;
  if (needed > MAX_LOCAL_FIELDS) return 0;
  unsigned capacity = field_capacity ? field_capacity * 2 : SLOTS;
  if (capacity < needed) capacity = needed;
  if (capacity > MAX_LOCAL_FIELDS) capacity = MAX_LOCAL_FIELDS;
  Value *fields = realloc(local_fields, capacity * sizeof(Value));
  if (!fields) return 0;
  local_fields = fields;
  field_capacity = capacity;
  return 1;
}

static void store(unsigned frame, unsigned slot, Value value) {
  if (slot >= used_slots[frame]) {
    while (used_slots[frame] < slot) frames[frame][used_slots[frame]++] = (Value){0};
    used_slots[frame] = slot + 1;
  }
  frames[frame][slot] = value;
}

static const unsigned char *functions[SLOTS];
static const unsigned char *enums[SLOTS];
static char input_text[LIMIT];
static size_t used;
static size_t depth;
static size_t frame_base[MAX_CALLS + 1];
// Verified loop exits unwind this many inner loops before taking effect.
static unsigned remaining_loops;

static jmp_buf abort_run;
static const char *failure;

static _Noreturn void fail(const char *message) {
  failure = message;
  longjmp(abort_run, 1);
}

static void mark(Record **pending, Record *record) {
  if (!record || record->marked) return;
  record->marked = 1;
  record->pending = *pending;
  *pending = record;
}

// Collect only at construction, while all initializer values are still on
// the operand stack. Enum wrappers preserve the underlying record pointer.
static void collect(unsigned frame) {
  Record *pending = NULL;
  for (size_t i = 0; i < depth; i++) mark(&pending, stack[i].record);
  for (unsigned f = 0; f <= frame; f++)
    for (unsigned i = 0; i < used_slots[f]; i++) mark(&pending, frames[f][i].record);
  while (pending) {
    Record *record = pending;
    pending = record->pending;
    for (unsigned i = 0; i < record->count; i++) mark(&pending, record->fields[i].record);
  }

  Record **link = &records;
  while (*link) {
    Record *record = *link;
    if (record->marked) {
      record->marked = 0;
      link = &record->next;
    } else {
      *link = record->next;
      live_fields -= record->count;
      free(record);
    }
  }
  field_budget = live_fields > SIZE_MAX / 2 ? SIZE_MAX : live_fields * 2;
  if (field_budget < INITIAL_FIELD_BUDGET) field_budget = INITIAL_FIELD_BUDGET;
}

static Record *allocate_record(unsigned count, unsigned frame) {
  if (count > field_budget - live_fields) collect(frame);
  Record *record = malloc(sizeof(Record) + count * sizeof(Value));
  if (!record) fail("Out of memory");
  *record = (Record){ .next = records, .count = count };
  records = record;
  live_fields += count;
  return record;
}

static void release_records(void) {
  while (records) {
    Record *next = records->next;
    free(records);
    records = next;
  }
  live_fields = 0;
}

static Value input_error(const char *message) {
  return (Value){ .tags = FAILURE_TAG, .text = message };
}

static Value read_line(void) {
  size_t start = used;
  int c;
  while ((c = getchar()) != EOF && c != '\n') {
    if (!c || used >= LIMIT - 1) {
      used = start;
      return input_error("Invalid input or line too long");
    }
    input_text[used++] = c;
  }
  if (ferror(stdin)) {
    used = start;
    return input_error("Input error");
  }
  if (c == EOF && used == start) return (Value){ .tags = FAILURE_TAG << 8 };
  if (c == '\n' && used > start && input_text[used - 1] == '\r') used--;
  if (used == LIMIT) return input_error("Input too long");
  input_text[used++] = 0;
  return (Value){ .text = input_text + start };
}

static Value pop(void) {
  if (!depth) fail("Stack underflow");
  return stack[--depth];
}

static void push_value(Value value) {
  if (depth == LIMIT) fail("Stack overflow");
  stack[depth++] = value;
}

static void push(int64_t value) {
  if (value < INT32_MIN || value > INT32_MAX) fail("Integer overflow");
  push_value((Value){ .number = value });
}

// The verifier checks every region before execution. A return propagates
// through nested branches until the caller consumes it.
static int execute(const unsigned char *code, size_t pc, size_t length,
                   unsigned frame, size_t *offset);

// Restore both stack cursors on every exit, including labelled jumps and ?.
// A pattern or loop binding is installed before entering its body.
static int scoped_execute(const unsigned char *code, size_t pc, size_t length,
                          unsigned frame, unsigned saved, size_t *offset) {
  unsigned fields = field_top;
  int result = execute(code, pc, length, frame, offset);
  used_slots[frame] = saved;
  field_top = fields;
  return result;
}

static int execute(const unsigned char *code, size_t pc, size_t length,
                   unsigned frame, size_t *offset) {
  Value *variables = frames[frame];
  while (pc < length) {
    *offset = pc;
    unsigned char op = code[pc++];
    if (op == 'R' || op == 'Q' || op == 'q' || op == 'd') {
      unsigned id = code[pc++];
      enums[id] = code + pc + 1;
      pc += 1 + code[pc];
    } else if (op == 'F') {
      unsigned id = code[pc++];
      unsigned count = enums[id][-1];
      // Verified local records have primitive fields and only field reads.
      // Their stack index stays in number. The GC sees no heap reference.
      if (local_sites[pc - 2] && reserve_fields(count)) {
        unsigned start = field_top;
        field_top += count;
        for (unsigned i = count; i; i--) local_fields[start + code[pc + i - 1]] = pop();
        push_value((Value){ .number = (int32_t)start });
      } else {
        Record *record = allocate_record(count, frame);
        for (unsigned i = count; i; i--) record->fields[code[pc + i - 1]] = pop();
        push_value((Value){ .record = record });
      }
      pc += count;
    } else if (op == 'w') {
      Value value = pop();
      Value owner = pop();
      owner.record->fields[code[pc++]] = value;
    } else if (op == 'f') {
      Value value = pop();
      unsigned index = code[pc++];
      push_value(value.record ? value.record->fields[index] : local_fields[value.number + index]);
    } else if (op == 'Z') {
      unsigned id = code[pc++];
      unsigned tag = code[pc++];
      Value value = enums[id][tag] ? pop() : (Value){0};
      value.tags = (value.tags << 8) | tag;
      push_value(value);
    } else if (op == 'D') {
      unsigned id = code[pc++];
      functions[id] = code + pc;
      pc += code[pc] + 2;
      pc += 2 + read_size(code + pc);
    } else if (op == 'M') {
      pc++;  // Verified reference type.
      unsigned id = code[pc++];
      Value method = { .number = id };
      if (code[pc++]) method.record = pop().record;
      push_value(method);
    } else if (op == 'C' || op == 'k') {
      if (frame == MAX_CALLS) fail("Call depth exceeded");
      unsigned operand = code[pc++];
      Value method = op == 'k' ? stack[depth - operand - 1] : (Value){ .number = operand };
      const unsigned char *signature = functions[method.number];
      unsigned count = signature[0];
      used_slots[frame + 1] = count;
      unsigned bound = method.record != NULL;
      for (unsigned i = count; i > bound; i--) frames[frame + 1][i - 1] = pop();
      if (op == 'k') pop();
      if (bound) frames[frame + 1][0] = (Value){ .record = method.record };
      frame_base[frame + 1] = depth;
      size_t header = (size_t)(signature - code) + count + 2;
      size_t start = header + 2;
      if (scoped_execute(code, start, start + read_size(code + header), frame + 1, 0, offset) != RETURNED)
        fail("Missing return");
    } else if (op == 'U') {
      Value result = pop();
      depth = frame_base[frame];
      push_value(result);
      return RETURNED;
    } else if (op == 'K' || op == 'A' || op == 'X' || op == 'Y') {
      remaining_loops = (op == 'X' || op == 'Y') ? code[pc++] : 0;
      return (op == 'K' || op == 'X') ? BROKEN : CONTINUED;
    } else if (op == 'J') {
      if (!pop().number) return BROKEN;
    } else if (op == 'P' || op == 'G' || op == 'H') {
      unsigned slot = 0;
      int64_t index = 0, stop = 0;
      if (op != 'P') {
        slot = code[pc++];
        stop = (int64_t)pop().number + (op == 'H');
        index = pop().number;
      }
      size_t end = pc + 2 + read_size(code + pc);
      unsigned saved = used_slots[frame];
      while (op == 'P' || index < stop) {
        if (op != 'P') store(frame, slot, (Value){ .number = (int32_t)index++ });
        size_t loop_base = depth;
        int exit_kind = scoped_execute(code, pc + 2, end, frame, saved, offset);
        if (exit_kind == RETURNED) return RETURNED;
        depth = loop_base;
        if (remaining_loops) {
          remaining_loops--;
          return exit_kind;
        }
        if (exit_kind == BROKEN) break;
      }
      pc = end;
    } else if (op == 'j') {
      Value value = pop();
      unsigned tag = value.tags & 255;
      value.tags >>= 8;
      pc++;  // The result type is used only by the verifier.
      size_t end = pc + 2 + read_size(code + pc);
      pc += 2;
      while (pc < end) {
        unsigned candidate = code[pc++];
        int bind = code[pc++];
        unsigned slot = bind ? code[pc++] : 0;
        size_t size = read_size(code + pc);
        pc += 2;
        if (candidate == tag) {
          unsigned saved = used_slots[frame];
          if (bind) store(frame, slot, value);
          int exit_kind = scoped_execute(code, pc, pc + size, frame, saved, offset);
          if (exit_kind != FALLTHROUGH) return exit_kind;
          break;
        }
        pc += size;
      }
      pc = end;
    } else if (op == 'I' || op == 'm') {
      Value condition = pop();
      int matched = condition.number != 0;
      int bind = 0;
      if (op == 'm') {
        matched = (condition.tags & 255) == code[pc++];
        condition.tags >>= 8;
        bind = code[pc++] != EMPTY;
      }
      unsigned saved = used_slots[frame];
      if (bind) {
        unsigned slot = code[pc++];
        if (matched) store(frame, slot, condition);
      }
      size_t middle = pc + 4 + read_size(code + pc);
      size_t end = pc + 4 + read_size(code + pc + 2);
      int exit_kind = scoped_execute(code, matched ? pc + 4 : middle, matched ? middle : end, frame, saved, offset);
      if (exit_kind != FALLTHROUGH) return exit_kind;
      pc = end;
    } else if (op == 'T' || op == 'B') {
      push_value((Value){ .text = op == 'T' ? "true" : "false", .number = op == 'T' });
    } else if (op == 'N') {
      if (length - pc < 4) fail("Truncated integer");
      int64_t value = 0;
      for (int shift = 0; shift < 32; shift += 8)
        value |= (int64_t)code[pc++] << shift;
      if (value > INT32_MAX) value -= 1LL << 32;
      push(value);
    } else if (op == 'S') {
      const unsigned char *end = memchr(code + pc, 0, length - pc);
      if (!end) fail("Unterminated string");
      push_value((Value){ .text = (const char *)code + pc });
      pc = (size_t)(end - code) + 1;
    } else if (op == 'r') {
      push_value(read_line());
    } else if (op == 'u' || op == '?' || op == 'b' || op == 'c') {
      Value value = pop();
      int failed = (value.tags & 255) == FAILURE_TAG;
      if (op == '?' && failed) {
        depth = frame_base[frame];
        push_value(value);
        return RETURNED;
      }
      value.tags >>= 8;
      if (op == 'b' || op == 'c') {
        unsigned saved = used_slots[frame];
        unsigned slot = op == 'b' ? code[pc++] : 0;
        size_t size = read_size(code + pc);
        pc += 2;
        if (failed) {
          if (op == 'b') store(frame, slot, value);
          int exit_kind = scoped_execute(code, pc, pc + size, frame, saved, offset);
          if (exit_kind != FALLTHROUGH) return exit_kind;
          pc += size;
          continue;
        }
        pc += size;
      } else if (failed) {
        fail(value.text ? value.text : "Expected a success value");
      }
      push_value(value);
    } else if (op == 'V' || op == 'L' || op == 't') {
      if (pc == length) fail("Missing variable slot");
      unsigned slot = code[pc++];
      if (op == 'V') store(frame, slot, pop());
      else {
        // Untrusted bytecode may try to load a moved slot after a branch.
        static const char moved[] = "Moved variable";
        if (variables[slot].text == moved) fail(moved);
        push_value(variables[slot]);
        if (op == 't') {
          // Dead aliases and bound callbacks must not keep the old root alive.
          Record *record = variables[slot].record;
          variables[slot] = (Value){ .text = moved };
          if (record) {
            for (unsigned i = 0; i < used_slots[frame]; i++)
              if (variables[i].record == record) variables[i] = (Value){ .text = moved };
          }
        }
      }
    } else if (op == '!' || op == 'W' || op == 'E') {
      FILE *out = op == 'E' ? stderr : stdout;
      Value value = pop();
      int result = value.text ? fprintf(out, "%s\n", value.text)
                              : fprintf(out, "%ld\n", (long)value.number);
      if (result < 0 || fflush(out)) fail("Output error");
    } else {
      Value rhs = pop();
      Value lhs = pop();
      if (strchr("=~<>[]", op)) {
        int64_t order = lhs.text ? strcmp(lhs.text, rhs.text) : (int64_t)lhs.number - rhs.number;
        int truth = 0;
        switch (op) {
          case '=': truth = order == 0; break;
          case '~': truth = order != 0; break;
          case '<': truth = order < 0; break;
          case '>': truth = order > 0; break;
          case '[': truth = order <= 0; break;
          case ']': truth = order >= 0; break;
        }
        push_value((Value){ .text = truth ? "true" : "false", .number = truth });
        continue;
      }
      if (rhs.text || lhs.text) fail("Expected integer operands");
      int64_t right = rhs.number;
      int64_t left = lhs.number;
      switch (op) {
        case '+': push(left + right); break;
        case '-': push(left - right); break;
        case '*': push(left * right); break;
        default: fail("Unknown instruction");
      }
    }
  }
  return FALLTHROUGH;
}

const char *run(const Program *program, size_t *offset) {
  failure = NULL;
  if (!setjmp(abort_run)) {
    depth = used = frame_base[0] = 0;
    field_budget = INITIAL_FIELD_BUDGET;
    used_slots[0] = field_top = 0;
    local_sites = program->local_sites;
    execute(program->code, 0, program->length, 0, offset);
  }
  release_records();
  free(local_fields);
  local_fields = NULL;
  field_top = field_capacity = 0;
  return failure;
}
