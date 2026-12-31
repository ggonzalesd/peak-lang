#ifndef CAUCE_AST_H
#define CAUCE_AST_H

#include "compiler.h"
#include <stdint.h>

// The tree records syntax only. Names and types are resolved by check.c.
// An "after" span is the token following a node, where type errors point.
typedef struct {
  const char *text;
  Span span, after;
} Name;

typedef struct Expr Expr;
typedef struct Statement Statement;
typedef struct TypeNode TypeNode;

typedef struct {
  Name name;
  TypeNode *type;
  TypeNode **payload;  // Types of an enum variant.
  size_t payload_count;
  int is_private, readonly;
  const char *label;  // Its name in other formats, if it has another one.
} Member;

// A type parameter and the interfaces it has to implement.
typedef struct {
  Name name;
  TypeNode **bounds;
  size_t bound_count;
} TypeParameter;

typedef enum { TYPE_NAME, TYPE_FAMILY, TYPE_SHAPE, TYPE_TUPLE, TYPE_LIST, TYPE_FUNCTION } TypeKind;

struct TypeNode {
  TypeKind kind;
  Name name;
  // Option and lists have one argument and Result has two. A function has its
  // result and maybe its error.
  TypeNode *arguments[2];
  TypeNode **parameters;  // Type arguments of a generic name, or types that a function takes.
  size_t parameter_count;
  Member *members;  // Fields, or the unnamed values of a tuple.
  size_t member_count;
  uint64_t length;  // Of an array, or zero in a list.
  Name *frozen;
  size_t frozen_count;
};

typedef struct {
  Name name;
  Expr *value;
} FieldValue;

// Statements followed by an optional value. A body without braces has
// only the value.
typedef struct {
  Span start, close;
  Statement **statements;
  size_t count;
  Expr *value;
} Body;

// A value of a match, or every one from first to last.
typedef struct {
  Expr *first, *last;  // A single value has no last.
  int inclusive;
} ValuePattern;

typedef struct {
  Span start;
  ValuePattern *choices;  // Replaces the variant.
  size_t choice_count;
  Name qualifier, variant;  // An absent qualifier has no text.
  Name *bindings;
  size_t binding_count;
  Span open;
  int rest;  // The pattern _ of everything without an arm.
} Pattern;

typedef struct {
  Pattern pattern;
  Body body;
} Arm;

typedef enum {
  EXPR_INTEGER, EXPR_FLOAT, EXPR_CHARACTER, EXPR_TEXT, EXPR_INTERPOLATION, EXPR_BOOLEAN, EXPR_UNARY, EXPR_NAME, EXPR_TYPE,
  EXPR_STRUCT, EXPR_MOCK, EXPR_TUPLE, EXPR_LIST, EXPR_FILL, EXPR_MATCH, EXPR_LAMBDA,
  EXPR_NAMED,  // An argument with a name, with its value in right.
  // The remaining kinds continue the expression in left.
  EXPR_MEMBER, EXPR_INDEX, EXPR_CALL, EXPR_AWAIT, EXPR_UNWRAP, EXPR_PROPAGATE, EXPR_CATCH, EXPR_BINARY,
} ExprKind;

typedef struct {
  Name name;
  TypeNode *type;  // Absent for the receiver or if the context gives it.
  struct FunctionNode *fallback;  // Returns the default value, if there is one.
} Parameter;

// An anonymous function. The body is in the expression.
typedef struct {
  Parameter *parameters;
  size_t parameter_count;
  TypeNode *result, *error;  // Optional.
} LambdaNode;

struct Expr {
  ExprKind kind;
  // First token, the operator or opening delimiter, and the next token.
  Span start, mark, after;
  Span close;
  Expr *left, *right;
  int operator;
  uint64_t number;  // Magnitude of an integer or truth of a bool.
  int negative;
  double real;
  const char *text;
  Name name;  // Member, catch binding or the type of a struct literal.
  TypeNode *type;  // Also the type arguments of a name or the interface of a mock.
  Expr **arguments;  // Call arguments, tuple or list values or parts of a string.
  size_t argument_count;
  FieldValue *fields;
  size_t field_count;
  Arm *arms;
  size_t arm_count;
  LambdaNode *lambda;
  Body body;
};

typedef struct {
  Statement **statements;
  size_t count;
} Block;

typedef enum {
  STATEMENT_LET, STATEMENT_ASSIGN, STATEMENT_EXPRESSION, STATEMENT_RETURN, STATEMENT_FAIL,
  STATEMENT_IF, STATEMENT_LOOP, STATEMENT_WHILE, STATEMENT_RANGE, STATEMENT_EACH, STATEMENT_BREAK, STATEMENT_CONTINUE,
  STATEMENT_TEST, STATEMENT_EXPECT,
} StatementKind;

// A test or a describe. The body is in the statement.
typedef struct {
  TestKind kind;
  const char *name;  // As written, with the {values} of a name with cases.
  const char *reason, *stops;
  unsigned timeout;
  Expr *title;
  Expr *condition;  // Of skip_if.
  Statement *cases;  // The loop after 'for', without a body.
} TestNode;

struct Statement {
  StatementKind kind;
  Span start;
  Name name;  // Variable or loop label.
  Name *names;  // Variables that receive the values of a tuple.
  size_t name_count;
  Name index;
  Expr *target;  // Left side of an assignment.
  int operator;  // Zero in a plain assignment.
  Span mark;
  int constant, exported;
  TypeNode *type;
  Expr *value, *end;  // A return without a value has none.
  Name moved;  // Replaces value in a transfer.
  Pattern *pattern;
  int inclusive;
  Block body, otherwise;
  TestNode *test;
  const Statement *tested;  // The test that a loop runs for each case.
};

typedef struct FunctionNode {
  Name name;
  Name owner;
  int is_static, is_private, is_native;
  int is_default;  // Gives the default value of a parameter.
  int is_required;  // An interface asks for it without a body.
  Span first;  // Token after the opening parenthesis.
  TypeParameter *generics;
  size_t generic_count;
  Parameter *parameters;
  size_t parameter_count;
  TypeNode *result, *error;
  Block body;
  Span after;
} FunctionNode;

typedef enum { ITEM_IMPORT, ITEM_TYPE, ITEM_ALIAS, ITEM_FUNCTION, ITEM_IMPL, ITEM_INTERFACE, ITEM_STATEMENT } ItemKind;

typedef struct {
  ItemKind kind;
  Span start;
  Name name;  // Module path, type or target of an impl.
  int list;   // The target of an impl is T[].
  Name *names;
  Name *locals;  // Names given to the imported ones.
  size_t name_count;
  unsigned module;  // Imported module.
  int exported;
  TypeParameter *generics;
  size_t generic_count;
  int record;
  Member *members;
  size_t member_count;
  TypeNode *type;  // Target of an alias or interface of an impl.
  FunctionNode **methods;  // Of an interface.
  size_t method_count;
  FunctionNode *function;
  Statement *statement;
} Item;

typedef struct {
  Item *items;
  size_t count;
  const char *library;  // Name of a std module, or NULL.
} Script;

// Modules with the imported ones first. The prelude has no code that runs, so
// it can follow the main script.
typedef struct {
  Script **scripts;
  size_t count;
  unsigned prelude;  // The module that every file knows.
} Tree;

// The module of names known by the compiler, such as console.
#define BUILTIN UINT32_MAX

#endif
