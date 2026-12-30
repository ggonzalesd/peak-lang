#include "program.h"
#include <string.h>

static const unsigned char *functions[SLOTS];
static const unsigned char *code;
static Type stack[LIMIT];
static size_t depth;
static size_t *offset;

static int valid_type(Type type) {
  return type >= INTEGER && type <= OPTIONAL_TEXT;
}

// Each region must balance its own stack and cannot consume outer operands.
static const char *region(size_t pc, size_t length, Type slots[SLOTS],
                          Type result_type, unsigned level, int *returns) {
  if (level > MAX_BLOCKS) return "Block nesting limit exceeded";
  size_t base = depth;
  while (pc < length) {
    *offset = pc;
    if (*returns) return "Unreachable instruction";
    unsigned op = code[pc++];
    switch (op) {
      case 'N':
        if (length - pc < 4) return "Truncated integer";
        pc += 4;
        stack[depth++] = INTEGER;
        break;
      case 'S': {
        const unsigned char *end = memchr(code + pc, 0, length - pc);
        if (!end) return "Unterminated string";
        pc = (size_t)(end - code) + 1;
        stack[depth++] = TEXT;
        break;
      }
      case 'D': {
        if (level || length - pc < 2) return "Invalid function header";
        unsigned id = code[pc++];
        unsigned count = code[pc++];
        if (functions[id] || length - pc < count + 3) return "Invalid function signature";
        functions[id] = code + pc - 1;
        Type parameters[SLOTS] = {EMPTY};
        for (unsigned i = 0; i < count; i++) {
          parameters[i] = code[pc++];
          if (!valid_type(parameters[i])) return "Invalid parameter type";
        }
        Type result = code[pc++];
        if (!valid_type(result)) return "Invalid return type";
        size_t size = read_size(code + pc);
        pc += 2;
        if (size > length - pc) return "Invalid function size";
        int returned = 0;
        const char *error = region(pc, pc + size, parameters, result, level + 1, &returned);
        if (error) return error;
        if (!returned) return "Missing return";
        pc += size;
        break;
      }
      case 'C': {
        if (pc == length) return "Missing function index";
        const unsigned char *signature = functions[code[pc++]];
        if (!signature) return "Unknown function";
        unsigned count = *signature++;
        if (depth - base < count) return "Stack underflow";
        depth -= count;
        for (unsigned i = 0; i < count; i++)
          if (stack[depth + i] != signature[i]) return "Invalid argument type";
        stack[depth++] = signature[count];
        break;
      }
      case 'U':
        if (!result_type || depth != base + 1 || stack[base] != result_type)
          return "Invalid return";
        depth--;
        *returns = 1;
        break;
      case 'I':
      case 'M': {
        if (depth != base + 1 || stack[base] != (op == 'M' ? OPTIONAL_TEXT : BOOLEAN))
          return "Invalid condition";
        depth--;
        Type nested[SLOTS];
        memcpy(nested, slots, sizeof nested);
        if (op == 'M') {
          if (pc == length) return "Missing pattern slot";
          unsigned slot = code[pc++];
          if (nested[slot]) return "Occupied pattern slot";
          nested[slot] = TEXT;
        }
        if (length - pc < 4) return "Missing branch lengths";
        size_t yes = read_size(code + pc);
        size_t total = read_size(code + pc + 2);
        pc += 4;
        if (yes > total || total > length - pc) return "Invalid branch lengths";
        int left = 0, right = 0;
        const char *error = region(pc, pc + yes, nested, result_type, level + 1, &left);
        if (error) return error;
        memcpy(nested, slots, sizeof nested);
        error = region(pc + yes, pc + total, nested, result_type, level + 1, &right);
        if (error) return error;
        *returns = left && right;
        pc += total;
        break;
      }
      case 'T':
      case 'B':
        stack[depth++] = BOOLEAN;
        break;
      case 'O':
        stack[depth++] = OPTIONAL_TEXT;
        break;
      case '=': case '~': case '<': case '>': case '[': case ']':
        if (depth < base + 2) return "Stack underflow";
        if (stack[depth - 1] != stack[depth - 2] || stack[depth - 1] == OPTIONAL_TEXT ||
            (op != '=' && op != '~' && stack[depth - 1] != INTEGER))
          return "Invalid comparison";
        depth--;
        stack[depth - 1] = BOOLEAN;
        break;
      case 'F':
        if (depth == base) return "Stack underflow";
        if (stack[depth - 1] != TEXT) return "Expected string fallback";
        break;
      case 'R':
        stack[depth++] = TEXT;
        break;
      case 'V':
      case 'L': {
        if (pc == length) return "Missing variable slot";
        unsigned slot = code[pc++];
        if (op == 'V') {
          if (depth == base) return "Stack underflow";
          if (level && slots[slot]) return "Occupied local slot";
          slots[slot] = stack[--depth];
        } else {
          if (!slots[slot]) return "Uninitialized variable";
          stack[depth++] = slots[slot];
        }
        break;
      }
      case '!':
      case 'E':
      case 'W':
        if (depth == base) return "Stack underflow";
        if (stack[depth - 1] == OPTIONAL_TEXT) return "Expected printable value";
        depth--;
        break;
      case '+':
      case '-':
      case '*':
        if (depth < base + 2) return "Stack underflow";
        if (stack[depth - 1] != INTEGER || stack[depth - 2] != INTEGER)
          return "Expected integer operands";
        depth--;
        break;
      default:
        return "Unknown instruction";
    }
  }
  return depth == base ? NULL : "Unbalanced stack";
}

const char *verify(const Program *program, size_t *location) {
  *location = 0;
  if (program->length > LIMIT) return "Program too large";
  memset(functions, 0, sizeof functions);
  code = program->code;
  offset = location;
  depth = 0;
  Type slots[SLOTS] = {EMPTY};
  int returns = 0;
  return region(0, program->length, slots, EMPTY, 0, &returns);
}
