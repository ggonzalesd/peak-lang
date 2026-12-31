#include "text.h"

const TextMethod text_methods[TEXT_METHODS] = {
  [TEXT_LENGTH] = { "length", 1, 0, {0}, INTEGER, PLAIN },
  [TEXT_BYTE_LENGTH] = { "byte_length", 1, 0, {0}, INTEGER, PLAIN },
  [TEXT_IS_EMPTY] = { "is_empty", 0, 0, {0}, BOOLEAN, PLAIN },
  [TEXT_CONTAINS] = { "contains", 0, 1, { TEXT }, BOOLEAN, PLAIN },
  [TEXT_STARTS_WITH] = { "starts_with", 0, 1, { TEXT }, BOOLEAN, PLAIN },
  [TEXT_ENDS_WITH] = { "ends_with", 0, 1, { TEXT }, BOOLEAN, PLAIN },
  [TEXT_INDEX_OF] = { "index_of", 0, 1, { TEXT }, INTEGER, OPTIONAL },
  [TEXT_SLICE] = { "slice", 0, 2, { INTEGER, INTEGER }, TEXT, OPTIONAL },
  [TEXT_TRIM] = { "trim", 0, 0, {0}, TEXT, PLAIN },
  [TEXT_TO_UPPER] = { "to_upper", 0, 0, {0}, TEXT, PLAIN },
  [TEXT_TO_LOWER] = { "to_lower", 0, 0, {0}, TEXT, PLAIN },
  [TEXT_REPLACE] = { "replace", 0, 2, { TEXT, TEXT }, TEXT, PLAIN },
  [TEXT_REPEAT] = { "repeat", 0, 1, { INTEGER }, TEXT, PLAIN },
  [TEXT_CHARS] = { "chars", 0, 0, {0}, CHAR, LISTED },
  [TEXT_BYTES] = { "bytes", 0, 0, {0}, U8, LISTED },
  [TEXT_SPLIT] = { "split", 0, 1, { TEXT }, TEXT, LISTED },
};

int valid_character(int64_t point) {
  return point > 0 && point <= 0x10FFFF && (point < 0xD800 || point > 0xDFFF);
}

size_t decode_character(const char *text, unsigned *point) {
  static const unsigned smallest[] = { 0, 0, 0x80, 0x800, 0x10000 };
  const unsigned char *bytes = (const unsigned char *)text;
  unsigned first = bytes[0];
  size_t size = first < 0x80 ? 1 : first >> 5 == 6 ? 2 : first >> 4 == 14 ? 3 : first >> 3 == 30 ? 4 : 0;
  unsigned value = size == 1 ? first : first & (0x7F >> size);
  // A zero terminator is not a continuation byte.
  for (size_t i = 1; i < size; i++) {
    if (bytes[i] >> 6 != 2) size = 0;
    else value = value << 6 | (bytes[i] & 63);
  }
  if (!size || value < smallest[size] || !valid_character(value)) {
    *point = 0xFFFD;
    return 1;
  }
  *point = value;
  return size;
}

size_t encode_character(unsigned point, char text[CHARACTER_BYTES]) {
  size_t size = point < 0x80 ? 1 : point < 0x800 ? 2 : point < 0x10000 ? 3 : 4;
  static const unsigned char leads[] = { 0, 0, 0xC0, 0xE0, 0xF0 };
  text[size] = 0;
  for (size_t i = size - 1; i; i--, point >>= 6) text[i] = (char)(0x80 | (point & 63));
  text[0] = (char)(leads[size] | point);
  return size;
}

typedef struct {
  unsigned first, last;  // Range of the uppercase letters.
  unsigned distance;     // One means that both cases alternate.
} CaseRange;

unsigned change_case(unsigned point, int upper) {
  static const CaseRange ranges[] = {
    { 'A', 'Z', 32 }, { 0xC0, 0xD6, 32 }, { 0xD8, 0xDE, 32 },
    { 0x100, 0x12E, 1 }, { 0x132, 0x136, 1 }, { 0x139, 0x147, 1 }, { 0x14A, 0x176, 1 }, { 0x179, 0x17D, 1 },
    { 0x386, 0x386, 38 }, { 0x388, 0x38A, 37 }, { 0x38C, 0x38C, 64 }, { 0x38E, 0x38F, 63 },
    { 0x391, 0x3A1, 32 }, { 0x3A3, 0x3AB, 32 },
    { 0x400, 0x40F, 80 }, { 0x410, 0x42F, 32 }, { 0x460, 0x480, 1 }, { 0x48A, 0x4BE, 1 }, { 0x4C0, 0x4C0, 15 }, { 0x4C1, 0x4CD, 1 }, { 0x4D0, 0x52E, 1 },
  };
  if (point == 0x178 && !upper) return 0xFF;
  if (point == 0xFF && upper) return 0x178;
  if (point == 0x3C2 && upper) return 0x3A3;
  for (size_t i = 0; i < sizeof ranges / sizeof *ranges; i++) {
    CaseRange range = ranges[i];
    unsigned capital = upper ? point - range.distance : point;
    if (capital < range.first || capital > range.last) continue;
    if (range.distance == 1 && (capital - range.first) % 2) continue;
    return upper ? capital : point + range.distance;
  }
  return point;
}
