#ifndef CAUCE_LIST_H
#define CAUCE_LIST_H

#include "program.h"

typedef enum {
  LIST_LENGTH, LIST_CAPACITY, LIST_IS_EMPTY, LIST_RESERVE, LIST_PUSH, LIST_INSERT, LIST_EXTEND, LIST_POP,
  LIST_REMOVE, LIST_CLEAR, LIST_CONTAINS, LIST_INDEX_OF, LIST_FIRST, LIST_LAST, LIST_SORT, LIST_REVERSE,
  LIST_CLONE, LIST_SLICE, LIST_SET, LIST_JOIN, LIST_METHODS,
} ListOperation;

typedef enum { ANY_ELEMENT, EQUAL_ELEMENT, ORDERED_ELEMENT, TEXT_ELEMENT } ElementRule;

// Parameters: i int, e element, l list or array of the same element, t string.
// Results: v void, i int, b bool, t string, e Option of the element, n Option
// of int, s same type, l Option of a list, r Result of void with IndexError.
typedef struct {
  const char *name;
  const char *parameters;
  char result;
  int property;  // Read without parentheses.
  int resizes;   // Not available in arrays.
  ElementRule rule;
} ListMethod;

extern const ListMethod list_methods[LIST_METHODS];

int valid_element(ElementRule rule, unsigned type);

#endif
