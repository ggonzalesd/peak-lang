#include "list.h"
#include "number.h"

const ListMethod list_methods[LIST_METHODS] = {
  [LIST_LENGTH] = { "length", "", 'i', 1, 0, ANY_ELEMENT },
  [LIST_CAPACITY] = { "capacity", "", 'i', 1, 1, ANY_ELEMENT },
  [LIST_IS_EMPTY] = { "is_empty", "", 'b', 0, 0, ANY_ELEMENT },
  [LIST_RESERVE] = { "reserve", "i", 'v', 0, 1, ANY_ELEMENT },
  [LIST_PUSH] = { "push", "e", 'v', 0, 1, ANY_ELEMENT },
  [LIST_INSERT] = { "insert", "ie", 'v', 0, 1, ANY_ELEMENT },
  [LIST_EXTEND] = { "extend", "l", 'v', 0, 1, ANY_ELEMENT },
  [LIST_POP] = { "pop", "", 'e', 0, 1, ANY_ELEMENT },
  [LIST_REMOVE] = { "remove", "i", 'e', 0, 1, ANY_ELEMENT },
  [LIST_CLEAR] = { "clear", "", 'v', 0, 1, ANY_ELEMENT },
  [LIST_CONTAINS] = { "contains", "e", 'b', 0, 0, EQUAL_ELEMENT },
  [LIST_INDEX_OF] = { "index_of", "e", 'n', 0, 0, EQUAL_ELEMENT },
  [LIST_FIRST] = { "first", "", 'e', 0, 0, ANY_ELEMENT },
  [LIST_LAST] = { "last", "", 'e', 0, 0, ANY_ELEMENT },
  [LIST_SORT] = { "sort", "", 'v', 0, 0, ORDERED_ELEMENT },
  [LIST_REVERSE] = { "reverse", "", 'v', 0, 0, ANY_ELEMENT },
  [LIST_CLONE] = { "clone", "", 's', 0, 0, ANY_ELEMENT },
  [LIST_SLICE] = { "slice", "ii", 'l', 0, 0, ANY_ELEMENT },
  [LIST_SET] = { "set", "ie", 'r', 0, 0, ANY_ELEMENT },
  [LIST_JOIN] = { "join", "t", 't', 0, 0, TEXT_ELEMENT },
};

int valid_element(ElementRule rule, unsigned type) {
  switch (rule) {
    case ANY_ELEMENT: return 1;
    case EQUAL_ELEMENT: return type < VOID;
    case ORDERED_ELEMENT: return type == TEXT || type == CHAR || is_number(type);
    default: return type == TEXT || type == CHAR;
  }
}
