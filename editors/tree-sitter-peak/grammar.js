/// <reference types="tree-sitter-cli/dsl" />
// The grammar of Peak for the editors. The real parser is in crates/syntax. This one
// accepts a little more, because `peak lsp` gives the errors.

const PRECEDENCE = { lambda: -1, catch: 0, unary: 10, postfix: 11 };

// The same order as `operator` in crates/syntax/src/parser/expressions.rs.
const OPERATORS = [
  ["||"],
  ["&&"],
  ["==", "!=", "<=", ">=", "<", ">"],
  ["|"],
  ["^"],
  ["&"],
  ["<<", ">>"],
  ["+", "-"],
  ["*", "/", "%"],
];

const ASSIGNMENTS = ["+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<=", ">>="];

// Words that are names unless something else follows.
const SOFT = [
  "assert", "decorator", "derive", "describe", "export", "extern", "from", "interface", "macro", "mock", "move", "native", "record", "test", "type",
];

const list = (rule) => seq(rule, repeat(seq(",", rule)), optional(","));
const text = (quote, content, interpolation, $) =>
  seq(quote, repeat(choice(content, $.escape, interpolation)), token.immediate(quote));

module.exports = grammar({
  name: "peak",

  word: ($) => $.identifier,
  extras: ($) => [/\s/, $.comment],
  externals: ($) => [$._types_open],
  supertypes: ($) => [$.expression, $.type, $.statement],

  conflicts: ($) => [
    // `for a! in` and `for a! {`.
    [$._each, $.expression],
    // `if ready {` and `Point {`.
    [$.expression, $.struct_literal],
    [$._name, $.reexport],
    // `(a, b)` and `(a, b) =>`.
    [$.expression, $.lambda_parameter],
    // `for (a, b) in` and `for (a, b) {`.
    [$.expression, $._binding, $.lambda_parameter],
    // `((a, b), c) in` and `((a, b), c) =>`.
    [$._binding, $.lambda_parameter],
    // `({ a })` and `({ a }) =>`.
    [$.field_binding, $.expression],
    // `-> Point {` and `-> Point { readonly x }`.
    [$.type, $.readonly_type],
    // `catch problem {` and `catch Point {`.
    [$.catch_expression, $.expression, $.struct_literal],
    // `test.skip "name" {` and `test.skip();`.
    [$._name, $.test],
    [$._name, $.assert_block],
    // `impl Box {` and a type such as `Box{readonly x}`.
    [$._impl_type, $.readonly_type],
    // `impl readonly Box {` and `readonly Box{readonly x}[]`.
    [$.readonly_value, $.readonly_type],
    // `readonly Box` and `readonly Box[]`.
    [$.type, $.readonly_value],
    // `record { x }` and `match record { 1 => 2 }`.
    [$._name, $.struct_literal],
    // `catch problem {}` and `catch Point {}`.
    [$.block, $.field_values],
    [$._name, $.field_value],
    // `[1, 2]` and `{ name }` after the name of a macro.
    [$.list, $.data_list],
    [$.block, $.data_object],
    [$._name, $.data_field],
    [$.list, $._data],
    // `Color.Red` and `shapes.Color.Red` in a pattern.
    [$._module, $.let_condition],
    [$._module, $.variant_pattern],
  ],

  rules: {
    source_file: ($) => repeat(choice($._item, $.statement)),

    comment: () =>
      token(choice(seq("//", /[^\n]*/), seq("/*", /[^*]*\*+([^/*][^*]*\*+)*/, "/"))),
    identifier: () => /[A-Za-z_][A-Za-z0-9_]*/,
    label: () => /'[A-Za-z_][A-Za-z0-9_]*/,

    // Declarations

    _item: ($) =>
      choice(
        $.import, $.reexport, $.struct, $.enum, $.type_alias, $.interface, $.function, $.library, $.impl, $.macro, $.derive, $.decorator,
      ),

    import: ($) =>
      choice(
        seq("from", field("path", $.string), "import", field("names", $.import_names), ";"),
        seq("import", field("path", $.string), optional(seq("as", field("module", $.identifier))), ";"),
      ),
    reexport: ($) =>
      choice(
        seq("export", field("names", $.import_names), "from", field("path", $.string), ";"),
        seq("export", "import", field("path", $.string), ";"),
      ),
    import_names: ($) => seq("{", list($.import_name), "}"),
    import_name: ($) =>
      seq(field("name", $.identifier), optional(seq("as", field("alias", $.identifier)))),

    attribute: ($) =>
      seq(
        "@",
        choice(
          seq(field("name", alias("derive", $.identifier)), "(", list($.named_type), ")"),
          seq(
            optional(seq(field("module", $.identifier), ".")),
            field("name", $.identifier),
            optional(field("arguments", $.arguments)),
          ),
        ),
      ),

    struct: ($) =>
      seq(
        repeat($.attribute),
        optional("export"),
        choice(seq(optional("parallel"), "struct"), "record"),
        field("name", alias($.identifier, $.type_identifier)),
        optional($.type_parameters),
        field("body", $.field_list),
      ),
    field_list: ($) => seq("{", optional(list($.field)), "}"),
    field: ($) =>
      seq(
        repeat($.attribute),
        repeat(choice("public", "private", "readonly")),
        field("name", $._field_name),
        ":",
        field("type", $.type),
      ),
    _field_name: ($) =>
      choice($.identifier, alias(choice("public", "private", "readonly"), $.identifier)),

    enum: ($) =>
      seq(
        repeat($.attribute),
        optional("export"),
        "enum",
        field("name", alias($.identifier, $.type_identifier)),
        optional($.type_parameters),
        field("body", $.variant_list),
      ),
    variant_list: ($) => seq("{", optional(list($.variant)), "}"),
    variant: ($) =>
      seq(
        repeat($.attribute),
        field("name", $.identifier),
        optional(seq("(", list($.type), ")")),
      ),

    type_alias: ($) =>
      seq(
        optional("export"),
        "type",
        field("name", alias($.identifier, $.type_identifier)),
        optional($.type_parameters),
        "=",
        field("type", $.type),
        ";",
      ),

    interface: ($) =>
      seq(
        optional("export"),
        optional("readonly"),
        "interface",
        field("name", alias($.identifier, $.type_identifier)),
        optional($.type_parameters),
        field("body", $.method_list),
      ),
    impl: ($) =>
      seq(
        optional("export"),
        optional(choice("default", "readonly")),
        "impl",
        optional($.type_parameters),
        optional(seq(field("interface", $.named_type), "for")),
        field("type", $._impl_type),
        field("body", $.method_list),
      ),
    _impl_type: ($) => choice($.named_type, $.readonly_value, $.list_type),
    macro: ($) =>
      seq(
        optional("export"),
        "macro",
        field("name", $.identifier),
        ":",
        field("form", $.identifier),
        field("body", $.method_list),
      ),
    // How `@derive` writes an interface.
    derive: ($) =>
      seq(
        optional("export"),
        "derive",
        "for",
        field("interface", alias($.identifier, $.type_identifier)),
        field("body", $.method_list),
      ),
    decorator: ($) => seq(optional("export"), "decorator", $._signature),
    method_list: ($) => seq("{", repeat(alias($.method, $.function)), "}"),
    method: ($) =>
      seq(optional(choice("public", "private")), optional("static"), optional("parallel"), optional("async"), optional("gen"), "fn", $._signature),

    function: ($) => seq(optional("export"), optional("native"), optional("parallel"), optional("async"), optional("gen"), "fn", $._signature),
    // `extern "sqlite3" { struct Db; fn close(db: Db) -> i32; }`.
    library: ($) =>
      seq(
        optional("export"),
        "extern",
        field("library", $.string),
        "{",
        repeat(choice($.pointer, alias($.foreign_function, $.function))),
        "}",
      ),
    pointer: ($) => seq(optional("export"), optional("parallel"), "struct", field("name", alias($.identifier, $.type_identifier)), ";"),
    foreign_function: ($) =>
      seq(
        optional("export"),
        optional("parallel"),
        optional("async"),
        "fn",
        field("name", $.identifier),
        field("parameters", alias($.foreign_parameters, $.parameters)),
        "->",
        field("returns", $.type),
        optional(seq("=", field("symbol", $.string))),
        ";",
      ),
    foreign_parameters: ($) => seq("(", optional(list(alias($.foreign_parameter, $.parameter))), ")"),
    foreign_parameter: ($) => seq(field("name", $.identifier), ":", optional("out"), field("type", $.type)),
    _signature: ($) =>
      seq(
        field("name", $.identifier),
        optional($.type_parameters),
        field("parameters", $.parameters),
        $._returns,
        choice(field("body", $.block), ";"),
      ),
    _returns: ($) =>
      prec.right(
        choice(
          seq("->", optional("from"), field("returns", $.type), optional($._fails)),
          seq("yield", field("yields", $.type), optional(seq("->", optional("from"), field("returns", $.type))), optional($._fails)),
        ),
      ),
    _fails: ($) => seq("!", field("error", $.type)),
    parameters: ($) => seq("(", optional(list($.parameter)), ")"),
    parameter: ($) =>
      seq(
        // What a decorator gave, as in `@column: Option<Column>`.
        optional("@"),
        choice(field("name", $.identifier), $.names, $.fields),
        // `body: from Body`.
        optional(seq(":", optional("from"), field("type", $.type))),
        optional(seq("=", field("value", $.expression))),
      ),

    // Types

    type: ($) =>
      choice(
        $.named_type, $.readonly_type, $.readonly_value, $.list_type, $.function_type, $.readonly_function,
        $.tuple_type, $.struct_type, $.parenthesized_type,
      ),
    named_type: ($) =>
      seq(optional($._module), field("name", alias($.identifier, $.type_identifier)), optional($.type_arguments)),
    // The `math` of `math.Point`.
    _module: ($) => seq(field("module", $.identifier), "."),
    type_arguments: ($) => seq("<", list(choice($.type, $.fallible_type)), ">"),
    // Task<int ! IoError>.
    fallible_type: ($) => seq(field("result", $.type), "!", field("error", $.type)),
    readonly_type: ($) =>
      seq($.named_type, "{", list(seq("readonly", $.identifier)), "}"),
    readonly_value: ($) =>
      choice(
        // `readonly T[]` is a readonly list, and not a list of `readonly T`.
        prec.dynamic(1, prec(-1, seq("readonly", $.list_type))),
        seq("readonly", choice($.named_type, $.tuple_type, $.struct_type)),
      ),
    list_type: ($) => prec(1, seq($.type, "[", optional($.integer), "]")),
    function_type: ($) =>
      prec.right(seq("fn", "(", optional(list(choice($.type, $.spread_type))), ")", $._returns)),
    // `fn(...A) -> R`.
    spread_type: ($) => seq("...", $.named_type),
    readonly_function: ($) => prec.right(1, seq("readonly", $.function_type)),
    parenthesized_type: ($) =>
      seq("(", choice($.function_type, $.readonly_function, $.readonly_value), ")"),
    tuple_type: ($) => seq("(", $.type, ",", list($.type), ")"),
    struct_type: ($) =>
      seq(
        choice("struct", "record"),
        "{",
        list(seq(field("field", $.identifier), ":", $.type)),
        "}",
      ),
    type_parameters: ($) => seq("<", list($.type_parameter), ">"),
    type_parameter: ($) =>
      seq(
        optional("readonly"),
        optional("..."),
        field("name", alias($.identifier, $.type_identifier)),
        optional(seq(":", $.named_type, repeat(seq("+", $.named_type)))),
      ),

    // Statements

    // The value at the end only goes in some blocks, but no editor needs to know it.
    block: ($) => seq("{", repeat($.statement), optional(field("value", $._transfer)), "}"),

    statement: ($) =>
      choice(
        $.let, alias($.using_rest, $.using), $.if, $.loop, $.for, $.return, $.fail, $.yield, $.break, $.continue, $.assignment,
        $.expression_statement, $.assert_block, $.test, $.describe,
      ),

    let: ($) =>
      seq(
        optional("export"),
        choice("let", "const"),
        choice(field("name", $.identifier), $.names, $.fields),
        optional(seq(":", field("type", $.type))),
        "=",
        field("value", $._transfer),
        ";",
      ),
    names: ($) => $._names,
    _names: ($) => seq("(", list($._binding), ")"),
    _binding: ($) => choice($._name, $.names, $.fields),
    // `{ name, age: years }`, which takes them from a struct.
    fields: ($) => seq("{", list($.field_binding), "}"),
    field_binding: ($) =>
      choice(field("name", $._name), seq(field("field", $._name), ":", $._binding)),
    _transfer: ($) => choice($.expression, $.move),
    move: ($) => seq("move", $.identifier),

    if: ($) =>
      seq(
        "if",
        field("condition", choice($.expression, $.let_condition)),
        field("body", $.block),
        optional(seq("else", field("else", choice($.block, $.if)))),
      ),
    let_condition: ($) =>
      seq(
        "let",
        optional(seq(optional(seq(optional($._module), field("type", alias($.identifier, $.type_identifier)))), ".")),
        field("variant", $.identifier),
        optional($._inside),
        "=",
        field("value", $.expression),
      ),

    loop: ($) => seq(optional(seq($.label, ":")), "loop", field("body", $.block)),
    for: ($) =>
      seq(
        optional(seq($.label, ":")),
        "for",
        choice(field("condition", $.expression), $._each),
        field("body", $.block),
      ),
    _each: ($) =>
      seq(
        choice(field("name", $._name), $.names, $.fields),
        optional($.lap),
        "in",
        choice(field("value", $.expression), $.range),
      ),
    // What a loop does with each item, as in `for line.await? in lines`.
    lap: ($) => choice(seq(".", "await", optional(choice("?", "!"))), "?", "!"),
    range: ($) => seq($.expression, choice("..", "..="), $.expression),

    return: ($) => seq("return", optional($._transfer), ";"),
    fail: ($) => seq("fail", $._transfer, ";"),
    yield: ($) => seq("yield", $._transfer, ";"),
    // `yield* other()`, which also has a value.
    delegate: ($) => prec.right(seq("yield", token.immediate("*"), $.expression)),
    break: ($) => seq("break", optional($.label), ";"),
    continue: ($) => seq("continue", optional($.label), ";"),
    assignment: ($) =>
      seq(
        field("target", $.expression),
        choice(
          seq("=", field("value", $._transfer)),
          seq(field("operator", choice(...ASSIGNMENTS)), field("value", $.expression)),
        ),
        ";",
      ),
    expression_statement: ($) => choice(seq($.expression, ";"), prec(-1, $.match), prec(-1, $.using), prec(-2, $.block)),

    // Tests

    assert_block: ($) =>
      seq(
        alias("assert", $.identifier),
        ".",
        field("name", $.identifier),
        $.arguments,
        field("body", $.block),
      ),
    test: ($) =>
      seq(
        "test",
        repeat($.modifier),
        field("name", $.string),
        optional(seq("stops", $.string)),
        optional(seq("for", $._each)),
        choice(field("body", $.block), ";"),
      ),
    describe: ($) => seq("describe", field("name", $.string), field("body", $.block)),
    modifier: ($) => seq(".", field("name", $.identifier), optional($.arguments)),

    // Expressions

    expression: ($) =>
      choice(
        $._name, $.generic_name, $.integer, $.float, $.negative, $.character, $.boolean, $.string,
        $.raw_string, $.list, $.tuple, $.parenthesized, $.macro_call, $.struct_literal, $.mock, $.match,
        $.lambda, $.delegate, $.async_block, $.using, prec(-3, $.block), $.unary, $.binary, $.call, $.member, $.await, $.index, $.unwrap,
        $.propagate, $.catch_expression,
      ),

    _name: ($) => choice($.identifier, alias(choice(...SOFT), $.identifier)),

    // `f<int>` before a call, a member or a literal.
    generic_name: ($) =>
      seq(field("name", $._name), alias($._name_types, $.type_arguments)),
    _name_types: ($) => seq(alias($._types_open, "<"), list(choice($.type, $.fallible_type)), ">"),

    integer: () =>
      token(
        choice(
          /[0-9](_?[0-9])*/,
          /0x[0-9a-fA-F](_?[0-9a-fA-F])*/,
          /0o[0-7](_?[0-7])*/,
          /0b[01](_?[01])*/,
        ),
      ),
    float: () =>
      token(
        choice(
          /[0-9](_?[0-9])*\.[0-9](_?[0-9])*([eE][+-]?[0-9](_?[0-9])*)?/,
          /[0-9](_?[0-9])*[eE][+-]?[0-9](_?[0-9])*/,
        ),
      ),
    character: () => token(choice(/'[^'\\\x00-\x1f]'/, /'\\([nrt"\\{}']|u\{[0-9a-fA-F]{1,6}\})'/)),
    boolean: () => choice("true", "false"),

    string: ($) =>
      text('"', alias(token.immediate(prec(1, /[^"\\{\r\n]+/)), $.content), $.interpolation, $),
    raw_string: ($) =>
      text(
        "`",
        alias(token.immediate(prec(1, choice(/[^`\\$]+/, "$"))), $.content),
        alias($.raw_interpolation, $.interpolation),
        $,
      ),
    escape: () => token.immediate(/\\([nrt"\\{}`$]|u\{[0-9a-fA-F]{1,6}\})/),
    interpolation: ($) => seq(token.immediate("{"), $.expression, "}"),
    raw_interpolation: ($) => seq(token.immediate(prec(2, "${")), $.expression, "}"),

    list: ($) =>
      seq("[", optional(choice(list($.expression), seq($.expression, ";", $.expression))), "]"),
    parenthesized: ($) => seq("(", $.expression, ")"),
    tuple: ($) => seq("(", $.expression, ",", list($.expression), ")"),

    // What goes after the name of a macro. A list or a block is always data there.
    macro_call: ($) =>
      prec(
        PRECEDENCE.unary,
        seq("#", field("name", $.identifier), optional(seq(".", field("name", $.identifier))), field("value", choice($.data_object, $.data_list, $.expression))),
      ),
    _data: ($) => choice($.data_object, $.data_list, $.expression),
    data_list: ($) => prec.dynamic(2, seq("[", optional(list($._data)), "]")),
    data_object: ($) => prec.dynamic(2, seq("{", optional(list($.data_field)), "}")),
    data_field: ($) =>
      choice(
        seq(field("key", choice($.identifier, $.string, $.data_key)), ":", field("value", $._data)),
        field("key", $.identifier),
      ),
    data_key: ($) => seq("[", $.expression, "]"),

    struct_literal: ($) =>
      prec.dynamic(
        -1,
        seq(field("name", choice($._name, $.generic_name, $.member, "struct", "record")), field("body", $.field_values)),
      ),
    mock: ($) => seq("mock", field("interface", $.named_type), field("body", $.field_values)),
    field_values: ($) =>
      seq("{", choice(optional(list($.field_value)), seq($.spread, optional(seq(",", optional(list($.field_value)))))), "}"),
    spread: ($) => seq("...", $.expression),
    field_value: ($) => seq(field("name", $.identifier), optional(seq(":", field("value", $.expression)))),

    unary: ($) => prec(PRECEDENCE.unary, seq(choice("-", "!", "~"), $.expression)),
    binary: ($) =>
      choice(
        ...OPERATORS.map((operators, index) =>
          prec.left(
            index + 1,
            seq(
              field("left", $.expression),
              field("operator", operators.length > 1 ? choice(...operators) : operators[0]),
              field("right", $.expression),
            ),
          ),
        ),
      ),

    call: ($) =>
      prec(PRECEDENCE.postfix, seq(field("function", $.expression), $.arguments)),
    arguments: ($) => seq("(", optional(list(choice($.expression, $.named_argument, $.spread))), ")"),
    named_argument: ($) => seq(field("name", $._name), ":", field("value", $.expression)),
    member: ($) =>
      prec(
        PRECEDENCE.postfix,
        seq(
          field("object", $.expression),
          ".",
          choice(
            seq(
              field("name", $.identifier),
              optional(alias($._name_types, $.type_arguments)),
            ),
            field("name", $.integer),
            // `value.0.1`, which is read as one number.
            field("name", $.float),
          ),
        ),
      ),
    await: ($) => prec(PRECEDENCE.postfix, seq($.expression, ".", "await")),
    index: ($) =>
      prec(PRECEDENCE.postfix, seq(field("object", $.expression), "[", $.expression, "]")),
    unwrap: ($) => prec(PRECEDENCE.postfix, seq($.expression, "!")),
    propagate: ($) => prec(PRECEDENCE.postfix, seq($.expression, "?")),
    catch_expression: ($) =>
      prec.right(
        PRECEDENCE.catch,
        seq(
          $.expression,
          "catch",
          choice(seq(optional(field("name", $._name)), $.block), $.expression),
        ),
      ),

    lambda: ($) =>
      prec.right(
        PRECEDENCE.lambda,
        seq(
          optional("async"),
          choice(
            field("parameter", $._name),
            seq("(", optional(list($.lambda_parameter)), ")", optional($._returns)),
          ),
          "=>",
          field("body", choice($.block, $.expression)),
        ),
      ),
    using: ($) =>
      seq("using", field("name", $.identifier), "=", field("value", $.expression), field("body", $.block)),
    // Until the end of the block around it.
    using_rest: ($) =>
      seq("using", field("name", $.identifier), "=", field("value", $.expression), ";"),
    async_block: ($) => seq("async", field("body", $.block)),
    lambda_parameter: ($) =>
      seq(
        // `(...values) =>`.
        choice(seq(optional("..."), field("name", $._name)), $.names, $.fields),
        optional(seq(":", field("type", $.type))),
      ),

    match: ($) =>
      seq("match", field("value", $.expression), "{", optional(list($.arm)), "}"),
    arm: ($) =>
      seq(
        field("pattern", choice($.rest, seq($._pattern, repeat(seq("|", $._pattern))))),
        "=>",
        field("body", choice($.block, $.expression)),
      ),
    rest: () => "_",
    _pattern: ($) => choice($.variant_pattern, $.tuple_pattern, $._value, $.value_range),
    _nested_pattern: ($) => choice($.variant_pattern, $.tuple_pattern),
    variant_pattern: ($) =>
      seq(
        optional(seq(optional($._module), field("type", alias($.identifier, $.type_identifier)))),
        ".",
        field("variant", $.identifier),
        optional($._inside),
      ),
    tuple_pattern: ($) => $._inside,
    _inside: ($) => seq("(", list($._part), ")"),
    _part: ($) =>
      choice(
        $.identifier,
        $.rest,
        seq($._nested_pattern, repeat(seq("|", $._nested_pattern))),
        seq(choice($._value, $.value_range), repeat(seq("|", choice($._value, $.value_range)))),
      ),
    _value: ($) =>
      choice(
        $.integer, $.float, $.negative, $.character, $.boolean, $.string, $.raw_string,
      ),
    // `-7.abs()` calls the method of -7.
    negative: ($) => prec(12, seq("-", choice($.integer, $.float))),
    value_range: ($) => seq($._value, choice("..", "..="), $._value),
  },
});
