(struct ["struct" "record"] @context name: (_) @name) @item
(enum "enum" @context name: (_) @name) @item
(interface "interface" @context name: (_) @name) @item
(type_alias "type" @context name: (_) @name) @item
(impl "impl" @context interface: (_) @context "for" @context type: (_) @name) @item
(impl . "impl" @context . (type_parameters)? . type: (_) @name) @item
(function "fn" @context name: (_) @name) @item
(macro "macro" @context name: (_) @name) @item
(decorator "decorator" @context name: (_) @name) @item
(derive "derive" @context "for" @context interface: (_) @name) @item
(field name: (_) @name) @item
(variant name: (_) @name) @item
(source_file (let ["let" "const"] @context name: (_) @name) @item)
(test "test" @context name: (_) @name) @item
(describe "describe" @context name: (_) @name) @item
