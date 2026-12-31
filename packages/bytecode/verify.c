#include "number.h"
#include "text.h"
#include "list.h"
#include "native.h"
#include <stdlib.h>
#include <string.h>

// A candidate is a literal immediately stored in a local. All paths share
// its site flag, so any escaping use disqualifies it for the entire region.
typedef struct {
  Type type;
  size_t site;
} Slot;

typedef struct {
  unsigned slot;
  Slot previous;
} Change;

typedef struct {
  Program *program;
  const unsigned char *code;
  size_t *offset;
  Type *stack;
  size_t depth;
  // Leaving a region undoes the slots it initialized.
  Slot *slots;
  Change *changes;
  size_t change_count;
  FunctionInfo *function;
  int has_break[MAX_BLOCKS];
} Verifier;

static const TypeInfo *info(const Verifier *v, Type type) {
  static const TypeInfo primitive;
  if (type < FIRST_ENUM || type - FIRST_ENUM >= v->program->type_count) return &primitive;
  return &v->program->types[type - FIRST_ENUM];
}

static int valid_type(const Verifier *v, Type type) {
  return (type >= INTEGER && type <= CHAR) || type == VOID || info(v, type)->kind;
}

static int is_enum(const TypeInfo *type) {
  return type->kind == 'Q' || type->kind == 'q' || type->kind == 'd';
}

static int is_list(const TypeInfo *type) {
  return type->kind == 'l' || type->kind == 'a';
}

static int read_number(const Verifier *v, size_t *pc, size_t end, unsigned bits, uint64_t *value) {
  *value = 0;
  for (unsigned shift = 0; *pc < end && shift < bits; shift += 7) {
    uint64_t part = v->code[*pc] & 127;
    if (bits - shift < 7 && part >> (bits - shift)) return 0;
    *value |= part << shift;
    if (v->code[(*pc)++] < 128) return 1;
  }
  return 0;
}

static int read_unsigned(const Verifier *v, size_t *pc, size_t end, unsigned *value) {
  uint64_t wide;
  if (!read_number(v, pc, end, 32, &wide)) return 0;
  *value = (unsigned)wide;
  return 1;
}

static int read_size(const Verifier *v, size_t *pc, size_t end, size_t *size) {
  unsigned value;
  if (!read_unsigned(v, pc, end, &value)) return 0;
  *size = value;
  return value <= end - *pc;
}

// Every initialized slot takes at least one byte of code, so valid slot
// numbers never reach the code length.
static int initialize(Verifier *v, unsigned slot, Type type, size_t site) {
  if (slot >= v->program->length || v->slots[slot].type) return 0;
  v->changes[v->change_count++] = (Change){ slot, v->slots[slot] };
  v->slots[slot] = (Slot){ type, site };
  if (slot >= v->function->slots) v->function->slots = slot + 1;
  return 1;
}

static void push(Verifier *v, Type type) {
  v->stack[v->depth++] = type;
  if (v->depth > v->function->operands) v->function->operands = v->depth;
}

static void undo(Verifier *v, size_t count) {
  while (v->change_count > count) {
    Change *change = &v->changes[--v->change_count];
    v->slots[change->slot] = change->previous;
  }
}

#define OPERAND(value, message) \
  unsigned value; \
  if (!read_unsigned(v, &pc, length, &value)) return message
#define SIZE(value, limit, message) \
  size_t value; \
  if (!read_size(v, &pc, limit, &value)) return message

static const char *region(Verifier *v, size_t pc, size_t length, Type result_type, unsigned level,
                          unsigned loop_depth, Type expected, int *exits);

// A binding operand is zero without a payload and slot + 1 otherwise.
static const char *bound_region(Verifier *v, size_t pc, size_t length, unsigned binding, Type payload,
                                Type result_type, unsigned level, unsigned loop_depth, Type expected, int *exits) {
  size_t saved = v->change_count;
  if (!binding != !payload) return "Invalid payload binding";
  if (binding && !initialize(v, binding - 1, payload, 0)) return "Occupied binding slot";
  const char *error = region(v, pc, length, result_type, level, loop_depth, expected, exits);
  undo(v, saved);
  return error;
}

static int text_enum(const TypeInfo *type, unsigned count) {
  if (type->kind != 'Q' || type->count != count) return 0;
  for (unsigned i = 0; i < count; i++)
    if (type->members[i] != TEXT) return 0;
  return 1;
}

static int io_error(const TypeInfo *type) {
  return text_enum(type, 2);
}

// Finds the C function the first time that its index appears.
static const char *native_call(Verifier *v, size_t base, unsigned index, const char *name, unsigned length) {
  Program *program = v->program;
  const Native *native = find_native(name, length);
  if (!native) return "Unknown native function, this file needs another version of Cauce";
  if (index > program->native_count) return "Invalid native index";
  if (index == program->native_count) {
    const Native **larger = realloc(program->natives, (index + 1) * sizeof *larger);
    if (!larger) return "Out of memory";
    program->natives = larger;
    larger[program->native_count++] = native;
  }
  if (program->natives[index] != native) return "Invalid native index";
  unsigned count = native_count(native);
  if (v->depth - base < count) return "Stack underflow";
  v->depth -= count;
  for (unsigned i = 0; i < count; i++)
    if (v->stack[v->depth + i] != native->parameters[i]) return "Invalid argument type";
  push(v, native->result);
  return NULL;
}

static int valid_result(const Verifier *v, char kind, unsigned result, unsigned owner, unsigned element) {
  const TypeInfo *type = info(v, result);
  switch (kind) {
    case 'v': return result == VOID;
    case 'i': return result == INTEGER;
    case 'b': return result == BOOLEAN;
    case 't': return result == TEXT;
    case 's': return result == owner;
    case 'e': return type->kind == 'q' && type->members[0] == element;
    case 'n': return type->kind == 'q' && type->members[0] == INTEGER;
    case 'l': {
      const TypeInfo *list = type->kind == 'q' ? info(v, type->members[0]) : type;
      return list->kind == 'l' && list != type && list->members[0] == element;
    }
    default:
      return type->kind == 'd' && type->members[0] == VOID && type->members[1] == INDEX_ERROR &&
             text_enum(info(v, INDEX_ERROR), 1);
  }
}

static const char *list_method(Verifier *v, size_t base, unsigned id, unsigned element, unsigned result) {
  if (id >= LIST_METHODS) return "Unknown list method";
  const ListMethod *method = &list_methods[id];
  size_t count = strlen(method->parameters);
  if (v->depth - base <= count) return "Stack underflow";
  v->depth -= count + 1;
  unsigned owner = v->stack[v->depth];
  const TypeInfo *list = info(v, owner);
  if (!is_list(list) || list->members[0] != element) return "Expected list operand";
  if ((method->resizes && list->kind == 'a') || !valid_element(method->rule, element)) return "Invalid list method";
  for (size_t i = 0; i < count; i++) {
    unsigned actual = v->stack[v->depth + 1 + i];
    char kind = method->parameters[i];
    int valid = kind == 'i' ? actual == INTEGER : kind == 't' ? actual == TEXT : kind == 'e' ? actual == element
              : is_list(info(v, actual)) && info(v, actual)->members[0] == element;
    if (!valid) return "Invalid argument type";
  }
  if (!valid_result(v, method->result, result, owner, element)) return "Invalid list method signature";
  push(v, result);
  return NULL;
}

// The types on top of the stack replaced by the result of an operator.
static const char *operator(Verifier *v, size_t base, unsigned type, unsigned op) {
  if (!op || !strchr("+-*/%_&|^`{}=~<>[]", op)) return "Unknown operator";
  if (is_float(type) && strchr("&|^`{}", op)) return "Invalid float operator";
  if (is_unsigned(type) && op == '_') return "Invalid unary operand";
  unsigned count = op == '_' || op == '`' ? 1 : 2;
  if (v->depth - base < count) return "Stack underflow";
  for (unsigned i = 0; i < count; i++)
    if (v->stack[--v->depth] != type) return "Invalid number operands";
  push(v, strchr("=~<>[]", op) ? BOOLEAN : type);
  return NULL;
}

// Each region must balance its own stack and cannot consume outer operands.
static const char *region(Verifier *v, size_t pc, size_t length, Type result_type, unsigned level,
                          unsigned loop_depth, Type expected, int *exits) {
  if (level > MAX_BLOCKS) return "Block nesting limit exceeded";
  const unsigned char *code = v->code;
  Type *stack = v->stack;
  size_t base = v->depth;
  size_t saved = v->change_count;
  size_t candidate = 0;
  *exits = FALLTHROUGH;
  while (pc < length) {
    *v->offset = pc;
    if (!(*exits & FALLTHROUGH)) return "Unreachable instruction";
    unsigned op = code[pc++];
    switch (op) {
      case 'N': {
        uint64_t raw;
        if (!read_number(v, &pc, length, 64, &raw)) return "Truncated integer";
        push(v, INTEGER);
        break;
      }
      case 'i': {
        OPERAND(type, "Missing number type");
        uint64_t raw;
        if (!read_number(v, &pc, length, 64, &raw)) return "Truncated integer";
        int64_t value = zigzag(raw);
        if (type == CHAR ? !valid_character(value) : !is_integer(type) || !number_fits(value, type == U64 && value < 0, type)) return "Integer out of range";
        push(v, type);
        break;
      }
      case 'R': {
        OPERAND(type, "Missing number type");
        if (!is_float(type)) return "Expected a float type";
        if (length - pc < 8) return "Truncated float";
        Number value = { .integer = read_bits(code, &pc) };
        if (type == F32 && value.real == value.real && (float)value.real != value.real) return "Invalid f32 value";
        push(v, type);
        break;
      }
      case 'x': {
        OPERAND(type, "Missing number type");
        if (!is_number(type)) return "Expected a number type";
        if (pc == length) return "Missing operator";
        const char *error = operator(v, base, type, code[pc++]);
        if (error) return error;
        break;
      }
      case 'v': case 'y': case 'Y': {
        OPERAND(from, "Missing number type");
        OPERAND(result, "Missing conversion type");
        if (v->depth == base || (!is_number(from) && from != CHAR) || stack[--v->depth] != from) return "Invalid conversion operand";
        unsigned to = result;
        if (op == 'Y') {
          const TypeInfo *type = info(v, result);
          if (type->kind != 'd' || type->members[FAILURE_TAG] != CAST_ERROR || !text_enum(info(v, CAST_ERROR), 1))
            return "Invalid conversion signature";
          to = type->members[SUCCESS_TAG];
        }
        if (from == CHAR || to == CHAR) {
          // Integers can only become a char after a check.
          if (from == to || op == 'y' || (op == 'v' && to == CHAR) || (from == CHAR ? !is_integer(to) : !is_integer(from)))
            return "Invalid conversion";
        } else if (!is_number(to) || (op == 'y' && (is_float(from) || is_float(to)))) {
          return "Invalid conversion";
        }
        if (op == 'v' && !is_float(to) && (is_float(from) || !number_widens(from, to))) return "Unsafe conversion";
        push(v, result);
        break;
      }
      case 'p': {
        OPERAND(result, "Missing conversion type");
        const TypeInfo *type = info(v, result);
        if (type->kind != 'd' || !is_number(type->members[SUCCESS_TAG]) || type->members[FAILURE_TAG] != PARSE_ERROR ||
            !text_enum(info(v, PARSE_ERROR), 2)) return "Invalid conversion signature";
        if (v->depth == base || stack[--v->depth] != TEXT) return "Expected text operand";
        push(v, result);
        break;
      }
      case 'O': {
        OPERAND(id, "Missing text method");
        OPERAND(result, "Missing text method");
        if (id >= TEXT_METHODS) return "Unknown text method";
        const TextMethod *method = &text_methods[id];
        const TypeInfo *type = info(v, result);
        int wrapped = method->wrapper == OPTIONAL ? type->kind == 'q' : type->kind == 'l';
        if (method->wrapper ? !wrapped || type->members[0] != method->result : result != method->result)
          return "Invalid text method signature";
        if (v->depth - base <= method->count) return "Stack underflow";
        if (method->wrapper == LISTED) {
          // The VM keeps the list and its next element on the stack.
          push(v, result);
          push(v, method->result);
          v->depth -= 2;
        }
        v->depth -= method->count + 1;
        if (stack[v->depth] != TEXT) return "Expected text operand";
        for (unsigned i = 0; i < method->count; i++)
          if (stack[v->depth + 1 + i] != method->parameters[i]) return "Invalid argument type";
        push(v, result);
        break;
      }
      case '0': {
        OPERAND(index, "Missing native function");
        OPERAND(size, "Missing native function");
        if (size > length - pc) return "Missing native function";
        const char *error = native_call(v, base, index, (const char *)v->code + pc, size);
        if (error) return error;
        pc += size;
        break;
      }
      case '#': {
        OPERAND(id, "Missing list type");
        OPERAND(count, "Missing list length");
        const TypeInfo *type = info(v, id);
        if (!is_list(type) || (type->kind == 'a' && type->length != count)) return "Invalid list type";
        if (v->depth - base < count) return "Stack underflow";
        for (unsigned i = 0; i < count; i++)
          if (stack[--v->depth] != type->members[0]) return "Invalid list element";
        push(v, id);
        break;
      }
      case '"': {
        OPERAND(id, "Missing list type");
        const TypeInfo *type = info(v, id);
        if (!is_list(type)) return "Invalid list type";
        if (v->depth - base < 2 || stack[--v->depth] != INTEGER || stack[--v->depth] != type->members[0])
          return "Invalid list element";
        push(v, id);
        break;
      }
      case '@': {
        OPERAND(id, "Missing list method");
        OPERAND(element, "Missing list method");
        OPERAND(result, "Missing list method");
        const char *error = list_method(v, base, id, element, result);
        if (error) return error;
        break;
      }
      case '(': case ')': case '\\': case ';': {
        unsigned value = EMPTY;
        if (op == ';') {
          if (v->depth == base) return "Stack underflow";
          value = stack[--v->depth];
        }
        if (v->depth - base < 2 || stack[v->depth - 1] != INTEGER || !is_list(info(v, stack[v->depth - 2])))
          return "Expected list and position";
        unsigned element = info(v, stack[v->depth - 2])->members[0];
        if (op == '\\') {
          push(v, element);
          break;
        }
        v->depth -= 2;
        if (op == ';' && value != element) return "Invalid list element";
        if (op == ')') push(v, element);
        if (op != '(') break;
        OPERAND(result, "Missing option type");
        if (info(v, result)->kind != 'q' || info(v, result)->members[0] != element) return "Invalid option type";
        push(v, result);
        break;
      }
      case '2':
        if (v->depth == base) return "Stack underflow";
        push(v, stack[v->depth - 1]);
        break;
      case ':': {
        OPERAND(slot, "Missing range slot");
        SIZE(size, length, "Invalid loop size");
        if (v->depth != base + 1 || !is_list(info(v, stack[base]))) return "Expected list operand";
        if (slot >= v->program->length) return "Invalid variable slot";
        if (loop_depth == MAX_BLOCKS) return "Block nesting limit exceeded";
        // The list stays below the operands of the body.
        int body = 0;
        const char *error = bound_region(v, pc, pc + size, slot + 1, info(v, stack[base])->members[0], result_type,
                                         level + 1, loop_depth + 1, EMPTY, &body);
        if (error) return error;
        *exits |= body & RETURNED;
        v->depth--;
        pc += size;
        break;
      }
      case 'X': {
        OPERAND(type, "Missing iteration type");
        OPERAND(slot, "Missing range slot");
        SIZE(size, length, "Invalid loop size");
        if (type != CHAR && type != U8) return "Invalid iteration type";
        if (v->depth != base + 1 || stack[base] != TEXT) return "Expected text operand";
        if (slot >= v->program->length) return "Invalid variable slot";
        if (loop_depth == MAX_BLOCKS) return "Block nesting limit exceeded";
        // The text stays below the operands of the body.
        int body = 0;
        const char *error = bound_region(v, pc, pc + size, slot + 1, type, result_type, level + 1, loop_depth + 1,
                                         EMPTY, &body);
        if (error) return error;
        *exits |= body & RETURNED;
        v->depth--;
        pc += size;
        break;
      }
      case 'e': {
        OPERAND(type, "Missing number type");
        if (v->depth == base || (!is_number(type) && type != CHAR) || stack[--v->depth] != type) return "Expected number operand";
        push(v, TEXT);
        break;
      }
      case 'S': {
        const unsigned char *end = memchr(code + pc, 0, length - pc);
        if (!end) return "Unterminated string";
        pc = (size_t)(end - code) + 1;
        push(v, TEXT);
        break;
      }
      case 'F': {
        size_t site = pc - 1;
        OPERAND(id, "Missing struct type");
        const TypeInfo *type = info(v, id);
        if (type->kind != 'R') return "Expected struct type";
        if (v->depth - base < type->count) return "Missing struct fields";
        int flat = 1;
        unsigned char seen[MAX_MEMBERS] = {0};
        v->depth -= type->count;
        for (unsigned i = 0; i < type->count; i++) {
          OPERAND(index, "Missing struct fields");
          if (index >= type->count || seen[index] || stack[v->depth + i] != type->members[index])
            return "Invalid struct field";
          seen[index] = 1;
          if (stack[v->depth + i] >= FIRST_ENUM) flat = 0;
        }
        if (flat && pc < length && code[pc] == 'V') {
          v->program->local_sites[site] = 1;
          candidate = site + 1;
        }
        push(v, id);
        break;
      }
      case 'w': {
        if (v->depth - base < 2) return "Missing field assignment operands";
        OPERAND(index, "Missing field index");
        Type value = stack[--v->depth];
        const TypeInfo *owner = info(v, stack[--v->depth]);
        if (owner->kind != 'R' || index >= owner->count || owner->members[index] != value)
          return "Invalid field assignment";
        break;
      }
      case 'f': {
        if (v->depth == base) return "Missing field operand";
        OPERAND(index, "Missing field index");
        const TypeInfo *owner = info(v, stack[v->depth - 1]);
        if (owner->kind != 'R' || index >= owner->count) return "Invalid field access";
        stack[v->depth - 1] = owner->members[index];
        break;
      }
      case 'Z': {
        OPERAND(id, "Truncated enum constructor");
        OPERAND(tag, "Truncated enum constructor");
        const TypeInfo *type = info(v, id);
        if (!is_enum(type) || tag >= type->count) return "Unknown enum variant";
        Type payload = type->members[tag];
        if (payload) {
          if (v->depth == base || stack[v->depth - 1] != payload) return "Invalid variant argument";
          v->depth--;
        }
        push(v, id);
        break;
      }
      case 'M': {
        OPERAND(id, "Truncated method reference");
        const TypeInfo *type = info(v, id);
        if (type->kind != 'M') return "Invalid method reference";
        if (type->bound) {
          if (v->depth == base || stack[--v->depth] != v->program->functions[type->function].parameters[0])
            return "Invalid method receiver";
        }
        push(v, id);
        break;
      }
      case 'z': {
        OPERAND(id, "Truncated function value");
        OPERAND(target, "Truncated function value");
        const TypeInfo *type = info(v, id);
        if (type->kind != 'c' || target >= v->program->function_count) return "Invalid function value";
        const FunctionInfo *fn = &v->program->functions[target];
        // The values that it captured, or its receiver, go first.
        unsigned captured = fn->parameter_count == type->count;
        if (fn->parameter_count - captured != type->count - 1 || fn->result != type->members[type->count - 1])
          return "Invalid function value";
        for (unsigned i = captured; i < fn->parameter_count; i++)
          if (fn->parameters[i] != type->members[i - captured]) return "Invalid function value";
        if (captured) {
          if (v->depth == base || info(v, fn->parameters[0])->kind != 'R') return "Missing captured values";
          const TypeInfo *source = info(v, stack[--v->depth]);
          int method = source->kind == 'M' && source->bound && source->function == target;
          if (stack[v->depth] != fn->parameters[0] && !method) return "Invalid captured values";
        }
        push(v, id);
        break;
      }
      case 'k': {
        OPERAND(count, "Missing method argument count");
        if (v->depth - base <= count) return "Missing method reference";
        v->depth -= count;
        const TypeInfo *type = info(v, stack[--v->depth]);
        if (type->kind == 'c') {
          if (count != type->count - 1) return "Invalid method argument count";
          for (unsigned i = 0; i < count; i++)
            if (stack[v->depth + 1 + i] != type->members[i]) return "Invalid argument type";
          push(v, type->members[count]);
          break;
        }
        if (type->kind != 'M') return "Expected method reference";
        const FunctionInfo *fn = &v->program->functions[type->function];
        unsigned bound = type->bound;
        if (count + bound != fn->parameter_count) return "Invalid method argument count";
        for (unsigned i = 0; i < count; i++)
          if (stack[v->depth + 1 + i] != fn->parameters[bound + i]) return "Invalid argument type";
        push(v, fn->result);
        break;
      }
      case 'C': {
        OPERAND(id, "Missing function index");
        if (id >= v->program->function_count) return "Unknown function";
        const FunctionInfo *fn = &v->program->functions[id];
        if (v->depth - base < fn->parameter_count) return "Stack underflow";
        v->depth -= fn->parameter_count;
        for (unsigned i = 0; i < fn->parameter_count; i++)
          if (stack[v->depth + i] != fn->parameters[i]) return "Invalid argument type";
        push(v, fn->result);
        break;
      }
      case 'U':
        if (!result_type || v->depth != base + 1 || stack[base] != result_type)
          return "Invalid return";
        v->depth--;
        *exits = (*exits & ~FALLTHROUGH) | RETURNED;
        break;
      case 'J':
        if (!loop_depth || v->depth != base + 1 || stack[base] != BOOLEAN)
          return "Invalid loop condition";
        v->depth--;
        v->has_break[loop_depth - 1] = 1;
        *exits |= BROKEN;
        break;
      case 'K':
      case 'A': {
        if (!loop_depth) return "Loop control outside a loop";
        OPERAND(distance, "Missing loop distance");
        if (distance >= loop_depth) return "Invalid loop distance";
        if (op == 'K') v->has_break[loop_depth - distance - 1] = 1;
        *exits = (*exits & ~FALLTHROUGH) | (op == 'K' ? BROKEN : CONTINUED);
        break;
      }
      case 'P':
      case 'G':
      case 'H': {
        unsigned binding = 0, index = EMPTY;
        if (op != 'P') {
          OPERAND(type, "Missing range type");
          index = type;
          if (v->depth != base + 2 || !is_integer(index) || stack[base] != index || stack[base + 1] != index)
            return "Invalid range operands";
          v->depth -= 2;
          OPERAND(slot, "Missing range slot");
          if (slot >= v->program->length) return "Invalid variable slot";
          binding = slot + 1;
        }
        if (v->depth != base) return "Invalid loop header";
        SIZE(size, length, "Invalid loop size");
        if (loop_depth == MAX_BLOCKS) return "Block nesting limit exceeded";
        v->has_break[loop_depth] = 0;
        int body = 0;
        const char *error = bound_region(v, pc, pc + size, binding, index, result_type,
                                         level + 1, loop_depth + 1, EMPTY, &body);
        if (error) return error;
        *exits |= body & RETURNED;
        if (op == 'P' && !v->has_break[loop_depth]) *exits &= ~FALLTHROUGH;
        pc += size;
        break;
      }
      case 'j': {
        if (v->depth == base) return "Invalid match header";
        const TypeInfo *subject = info(v, stack[--v->depth]);
        if (!is_enum(subject)) return "Expected enum subject";
        OPERAND(result, "Invalid match header");
        SIZE(size, length, "Invalid match signature");
        if (result && !valid_type(v, result)) return "Invalid match signature";
        size_t end = pc + size;
        unsigned char seen[MAX_MEMBERS] = {0};
        int outcomes = 0, rest = 0;
        for (unsigned i = 0; i < subject->count && !rest; i++) {
          unsigned tag, binding;
          if (!read_unsigned(v, &pc, end, &tag)) return "Missing match arm";
          // The last arm can take every other variant.
          rest = tag == MAX_MEMBERS;
          if (!rest && (tag >= subject->count || seen[tag])) return "Invalid match variant";
          if (!rest) seen[tag] = 1;
          if (!read_unsigned(v, &pc, end, &binding)) return "Missing match binding";
          SIZE(body, end, "Invalid match arm length");
          int branch;
          const char *error = bound_region(v, pc, pc + body, binding, rest ? EMPTY : subject->members[tag], result_type,
                                           level + 1, loop_depth, result, &branch);
          if (error) return error;
          outcomes |= branch;
          pc += body;
        }
        if (pc != end) return "Unexpected match data";
        *exits |= outcomes & ~FALLTHROUGH;
        // Without a result type the arms only run for their effects.
        if (result) push(v, result);
        else if (!(outcomes & FALLTHROUGH)) *exits &= ~FALLTHROUGH;
        break;
      }
      // A match with values, which every region reads from a slot. Each arm
      // has a test, but the last one takes everything else.
      case '.': {
        if (v->depth == base) return "Invalid match header";
        Type subject = stack[--v->depth];
        OPERAND(result, "Invalid match header");
        OPERAND(binding, "Missing match binding");
        if (!binding) return "Invalid match header";
        SIZE(size, length, "Invalid match signature");
        if (result && !valid_type(v, result)) return "Invalid match signature";
        size_t end = pc + size;
        int outcomes = 0, rest = 0;
        while (!rest) {
          SIZE(test, end, "Missing match arm");
          rest = !test;
          int branch;
          const char *error = rest ? NULL : bound_region(v, pc, pc + test, binding, subject, result_type, level + 1, loop_depth, BOOLEAN, &branch);
          if (error) return error;
          if (!rest) {
            if (branch != FALLTHROUGH) return "Invalid match test";
            pc += test;
          }
          SIZE(body, end, "Invalid match arm length");
          error = bound_region(v, pc, pc + body, binding, subject, result_type, level + 1, loop_depth, result, &branch);
          if (error) return error;
          outcomes |= branch;
          pc += body;
        }
        if (pc != end) return "Unexpected match data";
        *exits |= outcomes & ~FALLTHROUGH;
        if (result) push(v, result);
        else if (!(outcomes & FALLTHROUGH)) *exits &= ~FALLTHROUGH;
        break;
      }
      case 'I':
      case 'm': {
        if (v->depth != base + 1) return "Invalid condition";
        Type condition = stack[--v->depth];
        Type payload = EMPTY;
        unsigned binding = 0;
        if (op == 'm') {
          const TypeInfo *type = info(v, condition);
          OPERAND(tag, "Missing pattern variant");
          if (!is_enum(type) || tag >= type->count) return "Invalid enum pattern";
          payload = type->members[tag];
          if (!read_unsigned(v, &pc, length, &binding)) return "Missing pattern binding";
        } else if (condition != BOOLEAN) return "Invalid condition";
        int left = 0, right = 0;
        SIZE(yes, length, "Invalid branch length");
        const char *error = bound_region(v, pc, pc + yes, binding, payload, result_type, level + 1,
                                         loop_depth, EMPTY, &left);
        if (error) return error;
        pc += yes;
        SIZE(no, length, "Invalid branch length");
        error = region(v, pc, pc + no, result_type, level + 1, loop_depth, EMPTY, &right);
        if (error) return error;
        *exits = (*exits & ~FALLTHROUGH) | left | right;
        pc += no;
        break;
      }
      case 'T':
      case 'B':
        push(v, BOOLEAN);
        break;
      case 'r': {
        const TypeInfo *line = info(v, LINE_OPTION), *error = info(v, IO_ERROR), *result = info(v, LINE_RESULT);
        if (result->kind != 'd' || result->members[0] != LINE_OPTION || result->members[1] != IO_ERROR ||
            line->kind != 'q' || line->members[0] != TEXT || !io_error(error))
          return "Invalid input signature";
        push(v, LINE_RESULT);
        break;
      }
      case 'u': case '1': case '?': case 'c': {
        if (v->depth == base) return "Stack underflow";
        const TypeInfo *type = info(v, stack[--v->depth]);
        if (type->kind != 'q' && type->kind != 'd') return "Expected Option or Result";
        Type success = type->members[SUCCESS_TAG], failure = type->members[FAILURE_TAG];
        if (op == '1' && type->kind != 'q') return "Expected Option";
        if (op == '?') {
          const TypeInfo *result = info(v, result_type);
          if (result->kind != type->kind || result->members[FAILURE_TAG] != (unsigned)failure)
            return "Invalid propagation target";
          *exits |= RETURNED;
        } else if (op == 'c') {
          OPERAND(binding, "Missing fallback binding");
          SIZE(size, length, "Invalid fallback length");
          int exits_inner;
          const char *error = bound_region(v, pc, pc + size, binding, binding ? failure : EMPTY, result_type,
                                           level + 1, loop_depth, success, &exits_inner);
          if (error) return error;
          *exits |= exits_inner & ~FALLTHROUGH;
          pc += size;
        }
        push(v, success);
        break;
      }
      case 'd': {
        // Each position of the arguments appears once.
        OPERAND(count, "Missing argument count");
        if (count > 255 || v->depth - base < count) return "Invalid argument order";
        unsigned char used[255] = {0};
        Type moved[255];
        for (unsigned i = 0; i < count; i++) {
          OPERAND(source, "Missing argument position");
          if (source >= count || used[source]++) return "Invalid argument order";
          moved[i] = stack[v->depth - count + source];
        }
        for (unsigned i = 0; i < count; i++) stack[v->depth - count + i] = moved[i];
        break;
      }
      case 'q': {
        OPERAND(type, "Missing hash type");
        if (type == EMPTY || type > CHAR || v->depth < base + 2 || stack[v->depth - 1] != type || stack[v->depth - 2] != INTEGER)
          return "Invalid hash operands";
        v->depth--;
        break;
      }
      case '=': case '~': case '<': case '>': case '[': case ']':
        if (v->depth < base + 2) return "Stack underflow";
        if (stack[v->depth - 1] != stack[v->depth - 2] || (stack[v->depth - 1] > BOOLEAN && stack[v->depth - 1] != CHAR) ||
            (op != '=' && op != '~' && stack[v->depth - 1] == BOOLEAN))
          return "Invalid comparison";
        v->depth--;
        stack[v->depth - 1] = BOOLEAN;
        break;
      case 'V': {
        OPERAND(slot, "Missing variable slot");
        if (v->depth == base) return "Stack underflow";
        if (!initialize(v, slot, stack[--v->depth], candidate)) return "Occupied or invalid variable slot";
        candidate = 0;
        break;
      }
      case 't':
      case 'L': {
        OPERAND(slot, "Missing variable slot");
        if (slot >= v->program->length || !v->slots[slot].type) return "Uninitialized variable";
        Slot *local = &v->slots[slot];
        if (op == 't' && info(v, local->type)->kind != 'R') return "Expected a struct to move";
        // A move into another binding forwards the same proof. Every
        // other use except a field read may expose the record identity.
        if (local->site) {
          if (op == 't' && pc < length && code[pc] == 'V')
            candidate = local->site;
          else if (op != 'L' || pc == length || code[pc] != 'f')
            v->program->local_sites[local->site - 1] = 0;
        }
        push(v, local->type);
        break;
      }
      case 's': {
        OPERAND(slot, "Missing variable slot");
        if (v->depth == base) return "Stack underflow";
        if (slot >= v->program->length || !v->slots[slot].type || v->slots[slot].type != stack[--v->depth])
          return "Invalid variable assignment";
        break;
      }
      case 'g': {
        OPERAND(index, "Missing global index");
        if (index >= v->program->global_count) return "Unknown global variable";
        push(v, v->program->globals[index]);
        break;
      }
      case 'h': {
        OPERAND(index, "Missing global index");
        if (v->depth == base) return "Stack underflow";
        if (index >= v->program->global_count || v->program->globals[index] != stack[--v->depth])
          return "Invalid global assignment";
        break;
      }
      case 'n':
        push(v, VOID);
        break;
      case 'D':
        if (v->depth == base) return "Stack underflow";
        v->depth--;
        break;
      case '3': {
        OPERAND(first, "Missing test range");
        OPERAND(last, "Missing test range");
        if (first >= last) return "Invalid test range";
        push(v, BOOLEAN);
        break;
      }
      case '4': {
        OPERAND(event, "Missing test event");
        if (event < TEST_STARTED || event > TEST_NO_CASE) return "Invalid test event";
        break;
      }
      case '5':
        if (v->depth - base < 2 || stack[v->depth - 1] != TEXT || stack[v->depth - 2] != TEXT)
          return "Expected string operands";
        v->depth -= 2;
        break;
      // The expected text stays below the operands of the body.
      case '8':
      case '9': {
        unsigned kind = EXPECT_STOP;
        if (op == '8' && !read_unsigned(v, &pc, length, &kind)) return "Missing expectation";
        if (kind > EXPECT_ERROR) return "Invalid expectation";
        if (op == '8' && (v->depth == base || stack[v->depth - 1] != TEXT)) return "Expected string operand";
        SIZE(size, length, "Invalid block length");
        int inner;
        const char *error = region(v, pc, pc + size, result_type, level + 1, loop_depth, EMPTY, &inner);
        if (error) return error;
        *exits |= inner & ~FALLTHROUGH;
        pc += size;
        if (op == '8') v->depth--;
        else push(v, TEXT);
        break;
      }
      case '6':
        push(v, BOOLEAN);
        break;
      case '7':
        if (v->depth == base || stack[--v->depth] != TEXT) return "Expected string operand";
        break;
      case 'E':
      case 'W': {
        const TypeInfo *result = info(v, WRITE_RESULT);
        if (result->kind != 'd' || result->members[0] != VOID || result->members[1] != IO_ERROR ||
            !io_error(info(v, IO_ERROR))) return "Invalid output signature";
        if (v->depth == base) return "Stack underflow";
        if (!is_printable(stack[v->depth - 1])) return "Expected printable value";
        v->depth--;
        push(v, WRITE_RESULT);
        break;
      }
      case '$': {
        OPERAND(count, "Missing part count");
        if (!count || v->depth - base < count) return "Stack underflow";
        for (unsigned i = 0; i < count; i++)
          if (!is_printable(stack[--v->depth])) return "Expected printable value";
        push(v, TEXT);
        break;
      }
      case 'a':
      case 'o': {
        if (v->depth == base || stack[--v->depth] != BOOLEAN) return "Expected bool operand";
        SIZE(size, length, "Invalid operand length");
        int inner;
        const char *error = region(v, pc, pc + size, result_type, level + 1, loop_depth, BOOLEAN, &inner);
        if (error) return error;
        *exits |= inner & ~FALLTHROUGH;
        pc += size;
        push(v, BOOLEAN);
        break;
      }
      case '!':
        if (v->depth == base || stack[v->depth - 1] != BOOLEAN) return "Invalid unary operand";
        break;
      case '+': case '-': case '*': case '/': case '%': case '_':
      case '&': case '|': case '^': case '`': case '{': case '}': {
        const char *error = operator(v, base, INTEGER, op);
        if (error) return error;
        break;
      }
      default:
        return "Unknown instruction";
    }
  }
  undo(v, saved);
  if (expected) {
    if (!(*exits & FALLTHROUGH) && v->depth == base) return NULL;
    if (v->depth != base + 1 || stack[base] != expected || !(*exits & FALLTHROUGH))
      return "Invalid expression block value";
    v->depth--;
  }
  return v->depth == base ? NULL : "Unbalanced stack";
}

static const char *type_table(Verifier *v, size_t *position) {
  Program *program = v->program;
  size_t pc = *position, length = program->length;
  OPERAND(count, "Missing type table");
  if (count > length - pc) return "Invalid type count";
  program->types = calloc((size_t)count + 1, sizeof *program->types);
  if (!program->types) return "Out of memory";
  for (unsigned i = 0; i < count; i++) {
    TypeInfo *type = &program->types[program->type_count++];
    *v->offset = pc;
    if (pc == length) return "Truncated type table";
    unsigned char kind = v->code[pc++];
    type->kind = kind;
    if (kind == 'M') {
      OPERAND(function, "Truncated method type");
      OPERAND(bound, "Truncated method type");
      if (bound > 1) return "Invalid method type";
      type->function = function;
      type->bound = bound;
      continue;
    }
    if (!kind || !strchr("RQqdlac", kind)) return "Unknown type kind";
    OPERAND(members, "Truncated type definition");
    // The calls of a mock have an empty struct if the method takes nothing.
    if ((!members && kind != 'R') || members > MAX_MEMBERS || members > length - pc) return "Invalid member count";
    type->members = calloc(members + 1, sizeof *type->members);
    if (!type->members) return "Out of memory";
    type->count = members;
    for (unsigned j = 0; j < members; j++) {
      OPERAND(member, "Truncated type definition");
      if ((kind == 'R' || kind == 'c' || is_list(type)) && !member) return "Missing field type";
      // Types can refer to later entries and to themselves.
      if (member >= FIRST_ENUM && member - FIRST_ENUM >= count) return "Invalid member type";
      type->members[j] = member;
    }
    if ((kind == 'q' || kind == 'd') && (members != 2 || !type->members[0] || (kind == 'q') != !type->members[1]))
      return "Invalid standard enum";
    if (is_list(type) && members != 1) return "Invalid list type";
    if (kind == 'a') {
      OPERAND(size, "Truncated type definition");
      if (!size) return "Invalid array length";
      type->length = size;
    }
  }
  // A record ends the chain of tags. Heights that keep growing belong to an
  // enum that contains itself directly.
  for (int changed = 1; changed;) {
    changed = 0;
    for (unsigned i = 0; i < count; i++) {
      TypeInfo *type = &program->types[i];
      if (!is_enum(type)) continue;
      unsigned height = 1;
      for (unsigned j = 0; j < type->count; j++) {
        unsigned inner = info(v, type->members[j])->height;
        if (inner >= height) height = inner + 1;
      }
      if (height > MAX_TAGS) return "Enum nesting limit exceeded";
      if (height != type->height) changed = 1;
      type->height = height;
    }
  }
  *position = pc;
  return NULL;
}

static const char *global_table(Verifier *v, size_t *position) {
  Program *program = v->program;
  size_t pc = *position, length = program->length;
  *v->offset = pc;
  OPERAND(count, "Missing global table");
  if (count > length - pc) return "Invalid global count";
  program->globals = calloc((size_t)count + 1, sizeof *program->globals);
  if (!program->globals) return "Out of memory";
  program->global_count = count;
  for (unsigned i = 0; i < count; i++)
    if (!read_unsigned(v, &pc, length, &program->globals[i]) || !valid_type(v, program->globals[i]))
      return "Invalid global type";
  *position = pc;
  return NULL;
}

static const char *function_table(Verifier *v, size_t *position) {
  Program *program = v->program;
  size_t pc = *position, length = program->length;
  *v->offset = pc;
  OPERAND(count, "Missing function table");
  if (count > length - pc) return "Invalid function count";
  program->functions = calloc((size_t)count + 1, sizeof *program->functions);
  if (!program->functions) return "Out of memory";
  for (unsigned i = 0; i < count; i++) {
    *v->offset = pc;
    FunctionInfo *fn = &program->functions[program->function_count++];
    OPERAND(parameters, "Truncated function signature");
    if (parameters > length - pc) return "Invalid parameter count";
    fn->parameters = calloc((size_t)parameters + 1, sizeof *fn->parameters);
    if (!fn->parameters) return "Out of memory";
    fn->parameter_count = parameters;
    for (unsigned j = 0; j < parameters; j++) {
      if (!read_unsigned(v, &pc, length, &fn->parameters[j]) || !valid_type(v, fn->parameters[j]))
        return "Invalid parameter type";
    }
    if (!read_unsigned(v, &pc, length, &fn->result) || !valid_type(v, fn->result)) return "Invalid return type";
    SIZE(size, length, "Invalid function size");
    fn->start = pc;
    fn->end = pc += size;
  }
  for (size_t i = 0; i < program->type_count; i++) {
    TypeInfo *type = &program->types[i];
    if (type->kind != 'M') continue;
    if (type->function >= program->function_count) return "Unknown method in type table";
    FunctionInfo *fn = &program->functions[type->function];
    if (type->bound && (!fn->parameter_count || info(v, fn->parameters[0])->kind != 'R'))
      return "Invalid method receiver";
  }
  *position = pc;
  return NULL;
}

static const char *verify_function(Verifier *v, FunctionInfo *fn, unsigned level) {
  v->function = fn;
  for (unsigned i = 0; i < fn->parameter_count; i++)
    if (!initialize(v, i, fn->parameters[i], 0)) return "Invalid parameter";
  int exits;
  const char *error = region(v, fn->start, fn->end, fn->result, level, 0, EMPTY, &exits);
  if (!error && level && exits & FALLTHROUGH) error = "Missing return";
  undo(v, 0);
  return error;
}

static const char *verify_program(Verifier *v) {
  Program *program = v->program;
  size_t pc = 0;
  const char *error = type_table(v, &pc);
  if (!error) error = function_table(v, &pc);
  if (!error) error = global_table(v, &pc);
  if (error) return error;
  program->main.start = pc;
  program->main.end = program->length;
  for (size_t i = 0; i < program->function_count && !error; i++)
    error = verify_function(v, &program->functions[i], 1);
  return error ? error : verify_function(v, &program->main, 0);
}

const char *verify(Program *program, size_t *location) {
  *location = 0;
  release_analysis(program);
  // Each instruction leaves at most one operand and one initialized slot.
  size_t size = program->length + 1;
  Verifier v = {
    .program = program, .code = program->code, .offset = location,
    .stack = malloc(size * sizeof(Type)), .slots = calloc(size, sizeof(Slot)),
    .changes = malloc(size * sizeof(Change)),
  };
  program->local_sites = calloc(size, 1);
  const char *error = "Out of memory";
  if (v.stack && v.slots && v.changes && program->local_sites) error = verify_program(&v);
  free(v.stack);
  free(v.slots);
  free(v.changes);
  return error;
}
