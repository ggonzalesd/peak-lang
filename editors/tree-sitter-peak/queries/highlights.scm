; The colors of Peak, for Zed and Neovim. A later pattern wins. `peak lsp` then
; adds what needs the types, such as a variable that holds a function.

(identifier) @variable
((identifier) @variable.special
  (#eq? @variable.special "this"))

(comment) @comment
((comment) @comment.documentation
  (#match? @comment.documentation "^/[*][*][^*/]"))

; Values

(integer) @number
(float) @number
(boolean) @boolean
(character) @string
(string) @string
(raw_string) @string
(escape) @string.escape
(label) @label

(interpolation
  ["{" "${" "}"] @punctuation.special)

; Types

(type_identifier) @type
((type_identifier) @type.builtin
  (#any-of? @type.builtin
    "bool" "char" "decimal" "f32" "f64" "float" "i16" "i32" "i64" "i8" "int" "string" "u16" "u32"
    "u64" "u8" "void"))

; A name with a capital letter is a type: `Role.Admin`, `Point { x: 1 }`.
((identifier) @type
  (#match? @type "^[A-Z]"))

; Members

(field name: (identifier) @property)
(field_value name: (identifier) @property)
(struct_type field: (identifier) @property)
(readonly_type (identifier) @property)
(member name: (_) @property)
(named_argument name: (identifier) @variable.parameter)

(variant name: (identifier) @constructor)
(variant_pattern variant: (identifier) @constructor)
(let_condition variant: (identifier) @constructor)
(member
  object: (identifier) @type
  name: (identifier) @constructor
  (#match? @type "^[A-Z]")
  (#match? @constructor "^[A-Z]"))

; Functions

(function name: (identifier) @function)
(call function: (identifier) @function)
(call function: (generic_name name: (identifier) @function))
(call function: (member name: (identifier) @function.method))
(assert_block name: (identifier) @function.method)
(parameter name: (identifier) @variable.parameter)
(lambda parameter: (identifier) @variable.parameter)
(lambda_parameter name: (identifier) @variable.parameter)
(parameter (fields (field_binding name: (identifier) @variable.parameter)))
(lambda_parameter (fields (field_binding name: (identifier) @variable.parameter)))
((parameter name: (identifier) @variable.special)
  (#eq? @variable.special "this"))

(macro name: (identifier) @function.macro)
"derive" @keyword
"decorator" @keyword
"default" @keyword
"default" @keyword
(decorator name: (identifier) @attribute)
(parameter "@" @attribute)
(macro form: (identifier) @keyword)
(macro_call "#" @function.macro)
(macro_call name: (identifier) @function.macro)
(data_field key: (identifier) @property)
(data_field value: (identifier) @constant.builtin
  (#eq? @constant.builtin "null"))
(data_list (identifier) @constant.builtin
  (#eq? @constant.builtin "null"))

(attribute "@" @attribute)
(attribute name: (identifier) @attribute)

; Words

[
  "as" "async" "await" "using" "break" "catch" "const" "continue" "describe" "else" "enum" "export" "extern" "fail"
  "fn" "for" "from" "if" "impl" "import" "in" "interface" "let" "loop" "match" "mock" "move" "out"
  "macro" "native" "private" "public" "readonly" "record" "return" "gen" "parallel" "yield" "static" "stops" "struct" "test" "type"
] @keyword

(modifier name: (identifier) @keyword)

; Signs

[
  "!" "!=" "%" "%=" "&" "&&" "&=" "*" "*=" "+" "+=" "-" "-=" "->" ".." "..." "..=" "/" "/=" "<<"
  "<<=" "=" "==" "=>" ">=" ">>" ">>=" "<=" "?" "^" "^=" "|" "|=" "||" "~"
] @operator
(binary ["<" ">"] @operator)

["," "." ":" ";"] @punctuation.delimiter
["(" ")" "[" "]" "{" "}"] @punctuation.bracket
(type_arguments ["<" ">"] @punctuation.bracket)
(type_parameters ["<" ">"] @punctuation.bracket)
(interpolation ["{" "${" "}"] @punctuation.special)
(rest) @variable.special
