#include "program.h"
#include <string.h>

static const unsigned char *functions[SLOTS];
static const unsigned char *references[SLOTS];
// Each enum table starts with its variant count followed by payload types.
static const unsigned char *enums[SLOTS];
static unsigned char kinds[SLOTS], heights[SLOTS];
static const unsigned char *code;
static unsigned char *local_sites;

// A candidate is a literal immediately stored in a local. All paths share
// its site flag, so any escaping use disqualifies it for the entire region.
typedef struct {
  Type type;
  unsigned site;
} Slot;
static Type stack[LIMIT];
static size_t depth;
static size_t *offset;
static int has_break[MAX_BLOCKS];

static int valid_type(Type type) {
  return (type >= INTEGER && type <= BOOLEAN) ||
         (type >= FIRST_ENUM && (unsigned)type < SLOTS && (enums[type] || references[type]));
}

// Each region must balance its own stack and cannot consume outer operands.
static const char *region(size_t pc, size_t length, Slot slots[SLOTS],
                          Type result_type, unsigned level, unsigned loop_depth, Type expected, int *exits) {
  if (level > MAX_BLOCKS) return "Block nesting limit exceeded";
  size_t base = depth;
  unsigned candidate = 0;
  *exits = FALLTHROUGH;
  while (pc < length) {
    *offset = pc;
    if (!(*exits & FALLTHROUGH)) return "Unreachable instruction";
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
      case 'q':
      case 'd':
      case 'R':
      case 'Q': {
        if (level || length - pc < 2) return "Invalid enum header";
        unsigned id = code[pc++];
        unsigned count = code[pc++];
        if (id < FIRST_ENUM || references[id] || enums[id] || !count || length - pc < count)
          return "Invalid enum definition";
        if (op != 'R' && op != 'Q' && (count != 2 || !code[pc] || (op == 'q') != !code[pc + 1]))
          return "Invalid standard enum";
        unsigned height = 1;
        for (unsigned i = 0; i < count; i++) {
          unsigned payload = code[pc++];
          if (op == 'R' && !payload) return "Missing field type";
          if (payload && !valid_type(payload)) return "Invalid variant payload";
          if (heights[payload] >= height) height = heights[payload] + 1;
        }
        if (height > MAX_TAGS) return "Enum nesting limit exceeded";
        heights[id] = op == 'R' ? 0 : height;
        kinds[id] = op;
        enums[id] = code + pc - count - 1;
        break;
      }
      case 'F': {
        size_t site = pc - 1;
        if (pc == length) return "Missing struct type";
        unsigned id = code[pc++];
        if (kinds[id] != 'R') return "Expected struct type";
        unsigned count = enums[id][0];
        if (length - pc < count || depth - base < count) return "Missing struct fields";
        int flat = 1;
        unsigned char seen[SLOTS] = {0};
        depth -= count;
        for (unsigned i = 0; i < count; i++) {
          unsigned index = code[pc++];
          if (index >= count || seen[index] || stack[depth + i] != enums[id][index + 1])
            return "Invalid struct field";
          seen[index] = 1;
          if (stack[depth + i] >= FIRST_ENUM) flat = 0;
        }
        if (flat && pc < length && code[pc] == 'V') {
          local_sites[site] = 1;
          candidate = site + 1;
        }
        stack[depth++] = id;
        break;
      }
      case 'w': {
        if (depth - base < 2 || pc == length) return "Missing field assignment operands";
        Type value = stack[--depth];
        Type owner = stack[--depth];
        unsigned index = code[pc++];
        if (kinds[owner] != 'R' || index >= enums[owner][0] || enums[owner][index + 1] != value)
          return "Invalid field assignment";
        break;
      }
      case 'f': {
        if (depth == base || pc == length) return "Missing field operand";
        Type id = stack[depth - 1];
        unsigned index = code[pc++];
        if (kinds[id] != 'R' || index >= enums[id][0]) return "Invalid field access";
        stack[depth - 1] = enums[id][index + 1];
        break;
      }
      case 'Z': {
        if (length - pc < 2) return "Truncated enum constructor";
        unsigned id = code[pc++];
        unsigned tag = code[pc++];
        if (kinds[id] == 'R' || !enums[id] || tag >= enums[id][0]) return "Unknown enum variant";
        Type payload = enums[id][tag + 1];
        if (payload) {
          if (depth == base || stack[depth - 1] != payload) return "Invalid variant argument";
          depth--;
        }
        stack[depth++] = id;
        break;
      }
      case 'D': {
        if (level || length - pc < 2) return "Invalid function header";
        unsigned id = code[pc++];
        unsigned count = code[pc++];
        if (functions[id] || length - pc < count + 3) return "Invalid function signature";
        functions[id] = code + pc - 1;
        Slot parameters[SLOTS] = {0};
        for (unsigned i = 0; i < count; i++) {
          parameters[i].type = code[pc++];
          if (!valid_type(parameters[i].type)) return "Invalid parameter type";
        }
        Type result = code[pc++];
        if (!valid_type(result)) return "Invalid return type";
        size_t size = read_size(code + pc);
        pc += 2;
        if (size > length - pc) return "Invalid function size";
        int returned = 0;
        const char *error = region(pc, pc + size, parameters, result, level + 1, 0, EMPTY, &returned);
        if (error) return error;
        if (returned & FALLTHROUGH) return "Missing return";
        pc += size;
        break;
      }
      case 'M': {
        if (length - pc < 3) return "Truncated method reference";
        unsigned type = code[pc++];
        const unsigned char *descriptor = code + pc;
        const unsigned char *signature = functions[code[pc++]];
        unsigned bound = code[pc++];
        if (type < FIRST_ENUM || enums[type] || !signature || bound > 1 ||
            (references[type] && memcmp(references[type], descriptor, 2)))
          return "Invalid method reference";
        if (bound) {
          if (!signature[0] || kinds[signature[1]] != 'R' || depth == base ||
              stack[--depth] != signature[1]) return "Invalid method receiver";
        }
        references[type] = descriptor;
        stack[depth++] = type;
        break;
      }
      case 'k': {
        if (pc == length) return "Missing method argument count";
        unsigned count = code[pc++];
        if (depth - base <= count) return "Missing method reference";
        depth -= count;
        const unsigned char *descriptor = references[stack[--depth]];
        if (!descriptor) return "Expected method reference";
        const unsigned char *signature = functions[descriptor[0]];
        unsigned bound = descriptor[1];
        if (count + bound != signature[0]) return "Invalid method argument count";
        for (unsigned i = 0; i < count; i++)
          if (stack[depth + 1 + i] != signature[1 + bound + i]) return "Invalid argument type";
        stack[depth++] = signature[signature[0] + 1];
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
        *exits = (*exits & ~FALLTHROUGH) | RETURNED;
        break;
      case 'J':
        if (!loop_depth || depth != base + 1 || stack[base] != BOOLEAN)
          return "Invalid loop condition";
        depth--;
        has_break[loop_depth - 1] = 1;
        *exits |= BROKEN;
        break;
      case 'K':
      case 'A':
      case 'X':
      case 'Y': {
        if (!loop_depth) return "Loop control outside a loop";
        unsigned distance = 0;
        if (op == 'X' || op == 'Y') {
          if (pc == length) return "Missing loop distance";
          distance = code[pc++];
          if (distance >= loop_depth) return "Invalid loop distance";
        }
        int stop = op == 'K' || op == 'X';
        if (stop) has_break[loop_depth - distance - 1] = 1;
        *exits = (*exits & ~FALLTHROUGH) | (stop ? BROKEN : CONTINUED);
        break;
      }
      case 'P':
      case 'G':
      case 'H': {
        Slot nested[SLOTS];
        memcpy(nested, slots, sizeof nested);
        if (op != 'P') {
          if (depth != base + 2 || stack[base] != INTEGER || stack[base + 1] != INTEGER)
            return "Invalid range operands";
          depth -= 2;
          if (pc == length) return "Missing range slot";
          unsigned slot = code[pc++];
          if (nested[slot].type) return "Occupied range slot";
          nested[slot].type = INTEGER;
        }
        if (depth != base || length - pc < 2) return "Invalid loop header";
        size_t size = read_size(code + pc);
        pc += 2;
        if (size > length - pc) return "Invalid loop size";
        if (loop_depth == MAX_BLOCKS) return "Block nesting limit exceeded";
        has_break[loop_depth] = 0;
        int body = 0;
        const char *error = region(pc, pc + size, nested, result_type, level + 1, loop_depth + 1, EMPTY, &body);
        if (error) return error;
        *exits |= body & RETURNED;
        if (op == 'P' && !has_break[loop_depth]) *exits &= ~FALLTHROUGH;
        pc += size;
        break;
      }
      case 'j': {
        if (depth == base || length - pc < 3) return "Invalid match header";
        Type subject = stack[--depth];
        if (kinds[subject] == 'R') return "Expected enum subject";
        const unsigned char *table = enums[subject];
        Type result = code[pc++];
        size_t size = read_size(code + pc);
        pc += 2;
        if (!table || !valid_type(result) || size > length - pc) return "Invalid match signature";
        size_t end = pc + size;
        unsigned char seen[SLOTS] = {0};
        int outcomes = 0;
        for (unsigned i = 0; i < table[0]; i++) {
          if (end - pc < 2) return "Missing match arm";
          unsigned tag = code[pc++];
          if (tag >= table[0] || seen[tag]) return "Invalid match variant";
          seen[tag] = 1;
          Slot nested[SLOTS];
          memcpy(nested, slots, sizeof nested);
          Type payload = table[tag + 1];
          if (code[pc++] != payload) return "Invalid match payload";
          if (payload) {
            if (pc == end) return "Missing match binding";
            unsigned slot = code[pc++];
            if (nested[slot].type) return "Occupied match slot";
            nested[slot].type = payload;
          }
          if (end - pc < 2) return "Missing match arm length";
          size_t body = read_size(code + pc);
          pc += 2;
          if (body > end - pc) return "Invalid match arm length";
          int branch;
          const char *error = region(pc, pc + body, nested, result_type, level + 1,
                                     loop_depth, result, &branch);
          if (error) return error;
          outcomes |= branch;
          pc += body;
        }
        if (pc != end) return "Unexpected match data";
        *exits |= outcomes & ~FALLTHROUGH;
        stack[depth++] = result;
        break;
      }
      case 'I':
      case 'm': {
        if (depth != base + 1) return "Invalid condition";
        Type condition = stack[--depth];
        Type payload = EMPTY;
        if (op == 'm') {
          if (length - pc < 2 || kinds[condition] == 'R' || !enums[condition]) return "Invalid enum pattern";
          unsigned tag = code[pc++];
          payload = code[pc++];
          if (tag >= enums[condition][0] || payload != enums[condition][tag + 1])
            return "Invalid pattern payload";
        } else if (condition != BOOLEAN) return "Invalid condition";
        Slot nested[SLOTS];
        memcpy(nested, slots, sizeof nested);
        if (payload) {
          if (pc == length) return "Missing pattern slot";
          unsigned slot = code[pc++];
          if (nested[slot].type) return "Occupied pattern slot";
          nested[slot].type = payload;
        }
        if (length - pc < 4) return "Missing branch lengths";
        size_t yes = read_size(code + pc);
        size_t total = read_size(code + pc + 2);
        pc += 4;
        if (yes > total || total > length - pc) return "Invalid branch lengths";
        int left = 0, right = 0;
        const char *error = region(pc, pc + yes, nested, result_type, level + 1, loop_depth, EMPTY, &left);
        if (error) return error;
        memcpy(nested, slots, sizeof nested);
        error = region(pc + yes, pc + total, nested, result_type, level + 1, loop_depth, EMPTY, &right);
        if (error) return error;
        *exits = (*exits & ~FALLTHROUGH) | left | right;
        pc += total;
        break;
      }
      case 'T':
      case 'B':
        stack[depth++] = BOOLEAN;
        break;
      case 'r':
        if (kinds[LINE_RESULT] != 'd' || enums[LINE_RESULT][1] != LINE_OPTION ||
            enums[LINE_RESULT][2] != IO_ERROR || kinds[LINE_OPTION] != 'q' ||
            enums[LINE_OPTION][1] != TEXT || kinds[IO_ERROR] != 'Q' ||
            enums[IO_ERROR][1] != TEXT) return "Invalid input signature";
        stack[depth++] = LINE_RESULT;
        break;
      case 'u': case '?': case 'c': case 'b': {
        if (depth == base) return "Stack underflow";
        Type type = stack[--depth];
        if (kinds[type] != 'q' && kinds[type] != 'd') return "Expected Option or Result";
        Type success = enums[type][1], failure = enums[type][2];
        if (op == '?') {
          if (kinds[result_type] != kinds[type] || enums[result_type][2] != failure)
            return "Invalid propagation target";
          *exits |= RETURNED;
        } else if (op == 'c' || op == 'b') {
          Slot nested[SLOTS];
          memcpy(nested, slots, sizeof nested);
          if (op == 'b') {
            if (!failure || pc == length) return "Invalid catch binding";
            unsigned slot = code[pc++];
            if (nested[slot].type) return "Occupied catch slot";
            nested[slot].type = failure;
          }
          if (length - pc < 2) return "Missing fallback length";
          size_t size = read_size(code + pc);
          pc += 2;
          if (size > length - pc) return "Invalid fallback length";
          int exits_inner;
          const char *error = region(pc, pc + size, nested, result_type, level + 1,
                                     loop_depth, success, &exits_inner);
          if (error) return error;
          *exits |= exits_inner & RETURNED;
          pc += size;
        }
        stack[depth++] = success;
        break;
      }
      case '=': case '~': case '<': case '>': case '[': case ']':
        if (depth < base + 2) return "Stack underflow";
        if (stack[depth - 1] != stack[depth - 2] || stack[depth - 1] >= FIRST_ENUM ||
            (op != '=' && op != '~' && stack[depth - 1] != INTEGER))
          return "Invalid comparison";
        depth--;
        stack[depth - 1] = BOOLEAN;
        break;
      case 'V':
      case 't':
      case 'L': {
        if (pc == length) return "Missing variable slot";
        unsigned slot = code[pc++];
        if (op == 'V') {
          if (depth == base) return "Stack underflow";
          if (level && slots[slot].type) return "Occupied local slot";
          slots[slot] = (Slot){ .type = stack[--depth], .site = candidate };
          candidate = 0;
        } else {
          if (!slots[slot].type) return "Uninitialized variable";
          if (op == 't' && kinds[slots[slot].type] != 'R') return "Expected a struct to move";
          // A move into another binding forwards the same proof. Every
          // other use except a field read may expose the record identity.
          if (slots[slot].site) {
            if (op == 't' && pc < length && code[pc] == 'V')
              candidate = slots[slot].site;
            else if (op != 'L' || pc == length || code[pc] != 'f')
              local_sites[slots[slot].site - 1] = 0;
          }
          stack[depth++] = slots[slot].type;
        }
        break;
      }
      case '!':
      case 'E':
      case 'W':
        if (depth == base) return "Stack underflow";
        if (stack[depth - 1] >= FIRST_ENUM) return "Expected printable value";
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
  if (expected) {
    if (!(*exits & FALLTHROUGH) && depth == base) return NULL;
    if (depth != base + 1 || stack[base] != expected || !(*exits & FALLTHROUGH))
      return "Invalid expression block value";
    depth--;
  }
  return depth == base ? NULL : "Unbalanced stack";
}

const char *verify(Program *program, size_t *location) {
  *location = 0;
  if (program->length > LIMIT) return "Program too large";
  memset(kinds, 0, sizeof kinds);
  memset(heights, 0, sizeof heights);
  memset(enums, 0, sizeof enums);
  memset(functions, 0, sizeof functions);
  memset(references, 0, sizeof references);
  local_sites = program->local_sites;
  memset(local_sites, 0, LIMIT);
  code = program->code;
  offset = location;
  depth = 0;
  Slot slots[SLOTS] = {0};
  int returns = 0;
  return region(0, program->length, slots, EMPTY, 0, 0, EMPTY, &returns);
}
