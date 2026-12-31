# Porting check.c

Temporary, until every row of the table is done. Read docs/rust.md too.

## Parts

Each function of check.c belongs to one part, and each file of `src` to one
part. Edit only the files of your part. `base.rs`, `state.rs`, `types/query.rs`
and the `mod.rs` files are shared: add to them only what is missing and say so
in your report.

A stub returns `Err(missing("name"))`, or a value that does nothing if it
cannot fail. Those trivial values are not ported: replace them too. The
signatures were written from a first reading. Change one of your own if the C
needs it, and report any change to a function that another part calls. When
a function is done, set its `Done` to yes. The last part deletes the `allow` of
`lib.rs`.

Build with `CARGO_TARGET_DIR=build/rust-check cargo check -p peak-check
--offline` and format with `cargo fmt -p peak-check`.

## Translation

- Results are `peak_source::Result<T>`. `fail_at(span, code, format, ...)` is
  `return Err(error(span, "C...", format!(...)))` with `base::error`, which
  cuts the message at 255 bytes as the C does. `%.150s` is
  `peak_source::clip(text, 150)`. `fail(code, ...)` is `error` with
  `Span::default()`. The path is added once, at the end of `check`.
- A case that the C does not reach, and that would be a null pointer in it, is
  `Err(base::internal("..."))`. Never a default value.
- `Type` stays a number with `types::EMPTY` for none. The `is_*` questions are
  methods of `Checker` in `types/query.rs`. `has_kind(ty, METHOD)` is
  `method_of` or `is_method`.
- The members of a type are read with `members(ty)`, never with
  `definition(ty).members`: a view has none of its own.
- ORDER IS OBSERVABLE. Types and functions get numbers in the order in which
  they are registered, and these numbers and all slots end up in the bytecode,
  which must equal the one of the C byte for byte. Never reorder two calls that
  can register a type, a function, a local, a box or a group, or that can fail:
  the first error must be the same. C evaluates the items of a designated
  initializer in no fixed order, so check those with the C output.
- Nodes are `&'t` references into the tree. Copy the reference out
  (`let tree = self.tree;`) to avoid borrow problems. No clones of syntax nodes
  and no `Rc<RefCell>`. Clone small things (`Text`, ids, `Scope`) freely, and
  avoid clones of `Definition` in hot paths.
- No map whose order of iteration matters. Linear searches as in the C are
  fine, each one in one function so that it can get an index later.

## Regions

- There are no instruction pointers. `region` is the `Vec` being filled. `emit`
  returns a position in it.
- A body is built with `nested(|checker| ...)`, or `enter` and `leave`, and the
  instruction that holds it is pushed AFTER. The C pushes it before. The order
  of slots, types and functions must stay the one of the C.
- `Instruction *before` and `last` are positions: `Literal` covers
  `region[first..last]`, and `Compared::values` is the length of the region
  after the right side.
- `assert_condition` inserts before the call that compares: `split_off` or
  `Vec::insert` at `Compared::values`. `show_value` forgets instructions with
  `truncate`. A `for` over `chars()` or `bytes()` pops the `TextMethod` and
  pushes `Each` with its span.
- `adapt` changes the instructions of its range, not the nested ones. An
  `Op::Integer` above the i64 range has `large: Some(i)`, an entry of
  `large_literals`. When `adapt` changes its type or makes it a `Real`, set
  `is_integer` of the entry. The entry stays if the instruction is removed.
- `Op::ListMethod { list }` takes what the C puts in `operand`: the layout of
  the element. `Op::Each { kind }` is the element type as a byte.
  `IR_CLOSURE` has no flag and `IR_METHOD` no data: the type says it all.

## State

- `active` is `Option<Active>`, read with `active()` and `active_mut()`. A
  function that is not in `functions` yet is in `pending`: an anonymous one, a
  declared one while its signature is read, and the `Self` of `declare_impl`.
  Both of the last two must be `active` as in the C.
- `fn->origin == fn` is `origin.is_none()`. `origin_of(id)` gives the C
  `origin`.
- An anonymous function has no `writes`. Set `writes_in` to the declared
  function around it, mark fields with `mark_write`, and make `combine_calls`
  write there too.
- `ScopeEntry::bounds` is a position in `bound_lists`, so the copies of a scope
  see the limits added later, as with the C arrays. A new parameter gets an
  empty list.
- `Implementation::item` is None in the impl of a mock. `add_choice` compares
  the item of the impl of a function with the one of the found impl, both
  optional: with a mock it matches the functions without an impl, and the last
  one wins. Keep that.
- `loops.len()` is `loop_depth`. The C writes `loops[loop_depth]` before the
  header of a loop, where an anonymous function can overwrite it. Do not copy
  that bug: push the `LoopState` after the header, just before the body.
- A `Variant` pointer of the C becomes a clone taken at the same moment.

## Already elsewhere

- Number types: `peak_bytecode::number` (`is_number`, `from_name`, `name`,
  `fits`, `widens`, `minimum`, `maximum`, ...).
- `peak_bytecode::{list::LIST_METHODS, text::TEXT_METHODS}`,
  `list::valid_element`.
- `declares` and `find_export` of modules.c: `peak_syntax`.
- Native functions: `(self.find_native)(name)`.
- The C numbers of standard types, such as `LINE_RESULT`, are in
  `types/standard.rs`.

## Functions

In the order of check.c.

| C function | Rust | Part | Done |
| --- | --- | --- | --- |
| `same` | `==` | - | yes |
| `find_import` | imports::Checker::find_import | A | no |
| `reject_imported` | imports::Checker::reject_imported | A | no |
| `definition` | types::query | - | yes |
| `has_kind` | types::query | - | yes |
| `is_struct` | types::query | - | yes |
| `is_list` | types::query | - | yes |
| `is_enum` | types::query | - | yes |
| `is_failure` | types::query | - | yes |
| `layout` | types::query | - | yes |
| `emit` | base::Checker::emit | - | yes |
| `enter` | base::Checker::{enter, leave, nested} | - | yes |
| `expected_expression` | expressions::expression::Checker::expected_expression | B | no |
| `require_live` | ownership::Checker::require_live | C | no |
| `add` | `Vec::push` | - | yes |
| `defer` | effects::Checker::defer | A | no |
| `escape` | ownership::Checker::escape | C | no |
| `new_group` | ownership::Checker::new_group | C | no |
| `declared_function` | base::Checker::{declared, declared_function} | - | yes |
| `find_local` | variables::Checker::find_local | C | no |
| `binding` | variables::binding | C | no |
| `fixed_binding` | variables::fixed_binding | C | no |
| `find_global` | variables::Checker::find_global | C | no |
| `use_global` | variables::Checker::use_global | C | no |
| `first_local` | variables::Checker::first_local | C | no |
| `add_local` | variables::Checker::add_local | C | no |
| `capture` | variables::Checker::capture | C | no |
| `is_captured` | variables::Checker::is_captured | C | no |
| `read_local` | variables::Checker::read_local | C | no |
| `nesting` | types::query | - | yes |
| `is_abstract` | types::query | - | yes |
| `register_type` | types::standard::Checker::register_type | A | no |
| `standard_enum` | types::standard::Checker::standard_enum | A | no |
| `list_type` | types::standard::Checker::list_type | A | no |
| `standard_types` | types::standard::Checker::standard_types | A | no |
| `find_alias` | types::lookup::Checker::find_alias | A | no |
| `resolve_alias` | types::lookup::Checker::resolve_alias | A | no |
| `find_generic` | types::lookup::Checker::find_generic | A | no |
| `interface_in` | types::lookup::Checker::interface_in | A | no |
| `is_standard` | types::lookup::Checker::is_standard | A | no |
| `has_output` | types::lookup::Checker::has_output | A | no |
| `find_interface` | types::lookup::Checker::find_interface | A | no |
| `named_type` | types::lookup::Checker::named_type | A | no |
| `inside_impl` | types::lookup::Checker::inside_impl | A | no |
| `find_member` | types::lookup::Checker::find_member | A | no |
| `member_index` | types::lookup::Checker::member_index | A | no |
| `payload_type` | types::query | - | yes |
| `intern_view` | types::standard::Checker::intern_view | A | no |
| `intern_shape` | types::standard::Checker::intern_shape | A | no |
| `insert_field` | types::standard::insert_field | A | no |
| `function_type` | types::standard::Checker::function_type | A | no |
| `is_tuple` | types::query | - | yes |
| `value_annotation` | types::annotation::Checker::value_annotation | A | no |
| `applied_type` | types::annotation::Checker::applied_type | A | no |
| `annotation` | types::annotation::Checker::annotation | A | no |
| `is_reserved` | types::lookup::is_reserved | A | no |
| `opaque_type` | types::standard::Checker::opaque_type | A | no |
| `declare_parameters` | generics::scope::Checker::declare_parameters | A | no |
| `applied_interface` | generics::scope::Checker::applied_interface | A | no |
| `resolve_bounds` | generics::scope::Checker::resolve_bounds | A | no |
| `reserve_name` | types::declare::Checker::reserve_name | A | no |
| `declare_members` | types::declare::Checker::declare_members | A | no |
| `declare_type` | types::declare::Checker::declare_type | A | no |
| `tuple_type` | types::standard::Checker::tuple_type | A | no |
| `define_type` | types::declare::Checker::define_type | A | no |
| `enum_depth` | types::finite::Checker::enum_depth | A | no |
| `check_nesting` | types::finite::Checker::check_nesting | A | no |
| `instantiate_alias` | generics::instantiate::Checker::instantiate_alias | A | no |
| `instantiate_type` | generics::instantiate::Checker::instantiate_type | A | no |
| `declared_type` | types::declare::Checker::declared_type | A | no |
| `check_finite_types` | types::finite::Checker::check_finite_types | A | no |
| `define_types` | types::declare::Checker::define_types | A | no |
| `find_function` | functions::lookup::Checker::find_function | A | no |
| `with_self` | generics::scope::with_self | A | no |
| `family` | generics::scope::Checker::family | A | no |
| `type_arguments` | generics::scope::Checker::type_arguments | A | no |
| `parameter_bounds` | generics::scope::Checker::parameter_bounds | A | no |
| `find_method` | functions::lookup::Checker::find_method | A | no |
| `check_receiver` | functions::lookup::Checker::check_receiver | A | no |
| `use_function` | functions::lookup::Checker::use_function | A | no |
| `as_expected` | expressions::expression::Checker::as_expected | B | no |
| `signature_type` | functions::lookup::Checker::signature_type | A | no |
| `closure` | calls::call::Checker::closure | B | no |
| `method_value` | calls::call::Checker::method_value | B | no |
| `expression_value` | expressions::expression::Checker::expression_value | B | no |
| `upcoming` | expressions::expression::upcoming | B | no |
| `final_type` | expressions::expression::Checker::final_type | B | no |
| `require` | expressions::expression::require | B | no |
| `unexpected_argument` | calls::arguments::unexpected_argument | B | no |
| `wrong_argument` | calls::arguments::wrong_argument | B | no |
| `only_argument` | calls::arguments::only_argument | B | no |
| `lend` | calls::call::Checker::lend | B | no |
| `start_inference` | generics::infer::start_inference | A | no |
| `parameter_index` | generics::infer::parameter_index | A | no |
| `same_shape` | generics::infer::Checker::same_shape | A | no |
| `infer` | generics::infer::Checker::infer | A | no |
| `substitute` | generics::infer::Checker::substitute | A | no |
| `replace` | generics::infer::Checker::replace | A | no |
| `join_types` | types::text::Checker::join_types | A | no |
| `type_text` | types::text::Checker::type_text | A | no |
| `bound_text` | types::text::Checker::bound_text | A | no |
| `same_types` | generics::bounds::same_types | A | no |
| `unmet_bound` | generics::bounds::Checker::unmet_bound | A | no |
| `next_implementation` | interfaces::implementations::Checker::next_implementation | A | no |
| `find_implementation` | interfaces::implementations::Checker::find_implementation | A | no |
| `written_implementation` | interfaces::implementations::Checker::written_implementation | A | no |
| `is_comparable` | interfaces::implementations::Checker::is_comparable | A | no |
| `hash_problem` | interfaces::implementations::Checker::hash_problem | A | no |
| `builtin_arguments` | interfaces::implementations::Checker::builtin_arguments | A | no |
| `derive_hint` | generics::bounds::Checker::derive_hint | A | no |
| `reject_hash` | generics::bounds::Checker::reject_hash | A | no |
| `require_bounds` | generics::bounds::Checker::require_bounds | A | no |
| `infer_from_bounds` | generics::infer::Checker::infer_from_bounds | A | no |
| `inferred_value` | generics::infer::Checker::inferred_value | A | no |
| `require_inferred` | generics::infer::Checker::require_inferred | A | no |
| `explicit_types` | generics::infer::Checker::explicit_types | A | no |
| `instantiate_function` | generics::instantiate::Checker::instantiate_function | A | no |
| `match_arguments` | calls::arguments::Checker::match_arguments | B | no |
| `argument_value` | calls::arguments::argument_value | B | no |
| `complete_arguments` | calls::arguments::Checker::complete_arguments | B | no |
| `generic_call` | calls::call::Checker::generic_call | B | no |
| `call` | calls::call::Checker::call_function | B | no |
| `add_choice` | calls::overload::Checker::add_choice | B | no |
| `operator_methods` | calls::overload::Checker::operator_methods | B | no |
| `find_prelude` | functions::lookup::Checker::find_prelude | A | no |
| `named_methods` | calls::overload::Checker::named_methods | B | no |
| `accepts` | calls::overload::Checker::accepts | B | no |
| `choose` | calls::overload::Checker::choose | B | no |
| `call_method` | calls::call::Checker::call_method | B | no |
| `prelude_function` | calls::call::Checker::prelude_function | B | no |
| `call_prelude` | calls::call::Checker::call_prelude | B | no |
| `call_built` | calls::values::Checker::call_built | B | no |
| `equal_values` | calls::values::Checker::equal_values | B | no |
| `hash_value` | calls::values::Checker::hash_value | B | no |
| `display_value` | calls::values::Checker::display_value | B | no |
| `describe_value` | calls::values::Checker::describe_value | B | no |
| `differ_values` | calls::values::Checker::differ_values | B | no |
| `overloaded_call` | calls::overload::Checker::overloaded_call | B | no |
| `builtin_method` | calls::methods::Checker::builtin_method | B | no |
| `method_call` | calls::methods::Checker::method_call | B | no |
| `construct` | calls::constructors::Checker::construct | B | no |
| `constructor` | calls::constructors::Checker::constructor | B | no |
| `standard_constructor` | calls::constructors::Checker::standard_constructor | B | no |
| `struct_literal` | calls::constructors::Checker::struct_literal | B | no |
| `anonymous_literal` | calls::constructors::Checker::anonymous_literal | B | no |
| `body_value` | statements::blocks::Checker::body_value | C | no |
| `bind_payload` | matching::pattern::Checker::bind_payload | B | no |
| `unpack_payload` | matching::pattern::Checker::unpack_payload | B | no |
| `names_type` | matching::pattern::Checker::names_type | B | no |
| `arm_value` | matching::variants::Checker::arm_value | B | no |
| `match_type` | matching::variants::Checker::match_type | B | no |
| `order_values` | matching::choices::order_values | B | no |
| `covers` | matching::choices::covers | B | no |
| `compare_choice` | matching::choices::Checker::compare_choice | B | no |
| `test_choice` | matching::choices::Checker::test_choice | B | no |
| `match_choices` | matching::choices::Checker::match_choices | B | no |
| `match_expression` | matching::variants::Checker::match_expression | B | no |
| `match_value` | matching::variants::Checker::match_value | B | no |
| `fresh` | expressions::literals::Checker::fresh | B | no |
| `is_named` | types::query | - | yes |
| `reject_parameter` | expressions::unary::Checker::reject_parameter | B | no |
| `format_number` | expressions::unary::Checker::format_number | B | no |
| `builtin_module` | imports::builtin_module | A | no |
| `stream_method` | expressions::names::Checker::stream_method | B | no |
| `contains_all` | expressions::names::contains_all | B | no |
| `conversion` | expressions::names::Checker::conversion | B | no |
| `number_member` | expressions::names::Checker::number_member | B | no |
| `name_expression` | expressions::names::Checker::name_expression | B | no |
| `interpolation` | expressions::unary::Checker::interpolation | B | no |
| `unary` | expressions::unary::Checker::unary | B | no |
| `adapt` | expressions::literals::Checker::adapt | B | no |
| `unify` | expressions::literals::Checker::unify | B | no |
| `tuple_literal` | expressions::literals::Checker::tuple_literal | B | no |
| `list_literal` | expressions::literals::Checker::list_literal | B | no |
| `is_mutable` | expressions::literals::Checker::is_mutable | B | no |
| `fill_literal` | expressions::literals::Checker::fill_literal | B | no |
| `each_response` | mocks::Checker::each_response | B | no |
| `prelude_type` | mocks::Checker::prelude_type | B | no |
| `mock_method` | mocks::Checker::mock_method | B | no |
| `mock_type` | mocks::Checker::mock_type | B | no |
| `mock_field` | mocks::Checker::mock_field | B | no |
| `mock_literal` | mocks::Checker::mock_literal | B | no |
| `primary` | expressions::primary::Checker::primary | B | no |
| `recover` | errors::Checker::recover | B | no |
| `require_same_number` | expressions::binary::require_same_number | B | no |
| `arithmetic` | expressions::binary::Checker::arithmetic | B | no |
| `logical` | expressions::binary::Checker::logical | B | no |
| `compare` | expressions::compare::Checker::compare | B | no |
| `binary` | expressions::binary::Checker::binary | B | no |
| `compound` | expressions::binary::Checker::compound | B | no |
| `convert_error` | errors::Checker::convert_error | B | no |
| `unwrap_result` | errors::Checker::unwrap_result | B | no |
| `unwrap` | errors::Checker::unwrap_value | B | no |
| `is_position` | expressions::member::is_position | B | no |
| `text_method` | expressions::member::text_method | B | no |
| `text_member` | expressions::member::Checker::text_member | B | no |
| `is_list_function` | lists::is_list_function | B | no |
| `is_list_method` | lists::is_list_method | B | no |
| `list_function` | lists::Checker::list_function | B | no |
| `list_member` | lists::Checker::list_member | B | no |
| `index_operand` | expressions::member::Checker::index_operand | B | no |
| `known_position` | expressions::member::Checker::known_position | B | no |
| `key_method` | expressions::member::Checker::key_method | B | no |
| `index_value` | expressions::member::Checker::index_value | B | no |
| `is_mock` | expressions::member::Checker::is_mock | B | no |
| `member` | expressions::member::Checker::member | B | no |
| `call_value` | expressions::member::Checker::call_value | B | no |
| `expression` | expressions::expression::Checker::expression | B | no |
| `transfer` | statements::bindings::Checker::transfer | C | no |
| `value_end` | statements::bindings::value_end | C | no |
| `own` | ownership::Checker::own | C | no |
| `define` | statements::bindings::Checker::define | C | no |
| `unpack` | statements::bindings::Checker::unpack | C | no |
| `declaration` | statements::bindings::Checker::declaration | C | no |
| `assign_field` | statements::assign::Checker::assign_field | C | no |
| `assign_variable` | statements::assign::Checker::assign_variable | C | no |
| `assign_key` | statements::assign_index::Checker::assign_key | C | no |
| `assign_index` | statements::assign_index::Checker::assign_index | C | no |
| `assignment` | statements::assign::Checker::assignment | C | no |
| `show` | testing::show::Checker::show_value | C | no |
| `path_text` | testing::show::Checker::path_text | C | no |
| `show_variables` | testing::show::Checker::show_variables | C | no |
| `begin_failure` | testing::show::Checker::begin_failure | C | no |
| `end_failure` | testing::show::Checker::end_failure | C | no |
| `keep` | variables::Checker::store_hidden | C | no |
| `read_slot` | variables::Checker::read_slot | C | no |
| `show_calls` | testing::show::Checker::show_calls | C | no |
| `assert_condition` | testing::asserts::Checker::assert_condition | C | no |
| `float_argument` | testing::asserts::Checker::float_argument | C | no |
| `assert_close` | testing::asserts::Checker::assert_close | C | no |
| `expected_text` | testing::asserts::Checker::expected_text | C | no |
| `assert_fails` | testing::asserts::Checker::assert_fails | C | no |
| `is_assert` | testing::asserts::Checker::is_assert | C | no |
| `assertion` | testing::asserts::Checker::assertion | C | no |
| `discard_value` | statements::blocks::Checker::discard_value | C | no |
| `pattern_test` | matching::pattern::Checker::pattern_test | B | no |
| `test_event` | testing::cases::Checker::test_event | C | no |
| `test_code` | testing::cases::Checker::test_code | C | no |
| `test_case` | testing::cases::Checker::test_case | C | no |
| `test_body` | testing::cases::Checker::test_body | C | no |
| `add_test` | testing::cases::Checker::add_test | C | no |
| `expectation` | testing::cases::Checker::expectation | C | no |
| `conditional` | statements::conditional::Checker::conditional | C | no |
| `label_distance` | statements::loops::Checker::label_distance | C | no |
| `iterator_method` | statements::loops::Checker::iterator_method | C | no |
| `visit_iterator` | statements::loops::Checker::visit_iterator | C | no |
| `repetition` | statements::loops::Checker::repetition | C | no |
| `loop_exit` | statements::loops::Checker::loop_exit | C | no |
| `function_index` | not needed: functions are `FunctionId` | - | yes |
| `lambda_context` | lambdas::Checker::lambda_context | C | no |
| `lambda_result` | lambdas::Checker::lambda_result | C | no |
| `lambda_body` | lambdas::Checker::lambda_body | C | no |
| `lambda` | lambdas::Checker::lambda | C | no |
| `finish_environments` | effects::Checker::finish_environments | A | no |
| `function_exit` | statements::exits::Checker::function_exit | C | no |
| `statement` | statements::blocks::Checker::statement | C | no |
| `block` | statements::blocks::Checker::block | C | no |
| `native_name` | functions::bodies::Checker::native_name | A | no |
| `check_native` | functions::bodies::Checker::check_native | A | no |
| `implementation_of` | not needed: `Function::implementation` | - | yes |
| `is_declared` | functions::lookup::Checker::is_declared | A | no |
| `declare_function` | functions::declare::Checker::declare_function | A | no |
| `read_field` | built::helpers::Checker::read_field | C | no |
| `test_variant` | built::helpers::Checker::test_variant | C | no |
| `return_boolean` | built::helpers::Checker::return_boolean | C | no |
| `return_text` | built::helpers::Checker::return_text | C | no |
| `join` | built::helpers::joined | C | yes |
| `field_name` | built::helpers::Checker::field_name | C | no |
| `build_equal` | built::equality::Checker::build_equal | C | no |
| `build_hash` | built::equality::Checker::build_hash | C | no |
| `build_describe` | built::describe::Checker::build_describe | C | no |
| `return_difference` | built::describe::Checker::return_difference | C | no |
| `build_differ` | built::describe::Checker::build_differ | C | no |
| `build_mock` | built::mock::Checker::build_mock | C | no |
| `build_function` | functions::bodies::Checker::build_function | A | no |
| `check_function` | functions::bodies::Checker::check_function | A | no |
| `combine_calls` | effects::Checker::combine_calls | A | no |
| `satisfied` | effects::Checker::satisfied | A | no |
| `precedes` | effects::precedes | A | no |
| `check_deferred` | effects::Checker::check_deferred | A | no |
| `check_builtin` | imports::check_builtin | A | no |
| `is_exported_twice` | imports::is_exported_twice | A | no |
| `import_names` | imports::Checker::import_names | A | no |
| `has_own_argument` | interfaces::impls::Checker::has_own_argument | A | no |
| `impl_output` | interfaces::impls::Checker::impl_output | A | no |
| `declare_family` | interfaces::impls::Checker::declare_family | A | no |
| `declare_impl` | interfaces::impls::Checker::declare_impl | A | no |
| `declare_impls` | interfaces::impls::Checker::declare_impls | A | no |
| `declare_method` | functions::declare::Checker::declare_method | A | no |
| `declare_defaults` | functions::declare::Checker::declare_defaults | A | no |
| `declare_functions` | functions::declare::Checker::declare_functions | A | no |
| `matches_interface` | interfaces::contracts::Checker::matches_interface | A | no |
| `signature` | interfaces::contracts::Checker::signature | A | no |
| `set_contract` | interfaces::contracts::Checker::set_contract | A | no |
| `check_impl` | interfaces::contracts::Checker::check_impl | A | no |
| `export_types` | export::Checker::export_types | A | no |
| `export_functions` | export::Checker::export_functions | A | no |
| `check` | check::check | A | no |
