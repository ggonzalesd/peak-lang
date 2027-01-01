//! Writes the impls of `@derive`, as a program could write them by hand. Their
//! names start with `@`, which a program cannot write.

use std::rc::Rc;

use peak_source::Span;

use crate::ast::{
  Arm, Body, Condition, Conditional, Expr, ExprKind, FieldValue, FunctionNode, Impl, Import, ImportedName,
  Item, ItemKind, Member, Module, Name, Parameter, PartPattern, Pattern, PatternKind, Statement,
  StatementKind, Text, Transfer, TypeItem, TypeKind, TypeNode, TypeParameter,
};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Derive {
  Encode,
  Decode,
}

fn named(text: &str, span: Span) -> Name {
  Name { text: Text::from(text), span, after: span }
}

fn expression(kind: ExprKind, span: Span) -> Expr {
  Expr { start: span, mark: span, after: span, close: span, kind }
}

fn variable(name: &str, span: Span) -> Expr {
  expression(ExprKind::Name { name: named(name, span), ty: None }, span)
}

fn text(value: &str, span: Span) -> Expr {
  expression(ExprKind::Text(Text::from(value)), span)
}

fn number(value: usize, span: Span) -> Expr {
  expression(ExprKind::Integer { number: value as u64, negative: false }, span)
}

fn member(left: Expr, name: &str, span: Span) -> Expr {
  expression(ExprKind::Member { left: Box::new(left), name: named(name, span), ty: None }, span)
}

fn propagate(left: Expr, span: Span) -> Expr {
  expression(ExprKind::Propagate { left: Box::new(left) }, span)
}

fn list(values: Vec<Expr>, span: Span) -> Expr {
  expression(ExprKind::List(values), span)
}

/// A call of a function of std/data, with its type argument if it has one.
fn call(function: &str, type_argument: Option<TypeNode>, arguments: Vec<Expr>, span: Span) -> Expr {
  let name = named(function, span);
  let ty = type_argument.map(|argument| {
    let kind = TypeKind::Name { arguments: vec![argument] };
    Box::new(TypeNode { name: name.clone(), kind, frozen: Vec::new() })
  });
  let left = Box::new(expression(ExprKind::Name { name, ty }, span));
  expression(ExprKind::Call { left, arguments }, span)
}

fn type_name(name: &str, span: Span) -> TypeNode {
  TypeNode { name: named(name, span), kind: TypeKind::Name { arguments: Vec::new() }, frozen: Vec::new() }
}

fn statement(kind: StatementKind, span: Span) -> Statement {
  Statement { start: span, kind }
}

fn returns(value: Expr, span: Span) -> Statement {
  statement(StatementKind::Return(Some(Transfer::Value(value))), span)
}

fn label(member: &Member) -> &str {
  member.label.as_deref().unwrap_or(&member.name.text)
}

fn pair(name: &str, value: Expr, span: Span) -> Expr {
  expression(ExprKind::Tuple(vec![text(name, span), value]), span)
}

fn object(fields: Vec<Expr>, span: Span) -> Expr {
  call("@object", None, vec![list(fields, span)], span)
}

/// `object([("name", encoded(this.name)), ...])`
fn encode_struct(definition: &TypeItem, span: Span) -> Expr {
  let fields = definition.members.iter().map(|field| {
    let at = field.name.span;
    let value = member(variable("this", span), &field.name.text, at);
    pair(label(field), call("@encoded", None, vec![value], at), at)
  });
  object(fields.collect(), span)
}

/// `.B(v0) => object([("B", encoded(v0))])`
fn encode_variant(variant: &Member) -> Arm {
  let at = variant.name.span;
  let count = variant.payload.len();
  let mut bindings = Vec::with_capacity(count);
  let mut values = Vec::with_capacity(count);
  for index in 0..count {
    let name = format!("@{index}");
    bindings.push(PartPattern::Name(named(&name, at)));
    values.push(call("@encoded", None, vec![variable(&name, at)], at));
  }
  if count > 1 {
    values = vec![call("@list", None, vec![list(values, at)], at)];
  }
  let result = match values.pop() {
    Some(value) => object(vec![pair(label(variant), value, at)], at),
    None => call("@tag", None, vec![text(label(variant), at)], at),
  };
  let kind = PatternKind::Variant { qualifier: None, variant: variant.name.clone(), bindings, open: at };
  let body = Body { start: at, close: at, statements: Vec::new(), value: Some(Box::new(result)) };
  Arm { pattern: Pattern { start: at, kind }, body: Rc::new(body) }
}

/// `match this { .A => tag("A"), ... }`
fn encode_enum(definition: &TypeItem, span: Span) -> Expr {
  let value = Box::new(variable("this", span));
  let arms = definition.members.iter().map(encode_variant).collect();
  expression(ExprKind::Match { value, arms }, span)
}

/// `Self { name: field<string>(data, "name")?, ... }`
fn decode_struct(definition: &TypeItem, span: Span) -> Expr {
  let fields = definition.members.iter().map(|field| {
    let at = field.name.span;
    let arguments = vec![variable("@data", at), text(label(field), at)];
    let value = call("@field", field.ty.clone(), arguments, at);
    FieldValue { name: field.name.clone(), value: propagate(value, at) }
  });
  let fields = fields.collect();
  expression(ExprKind::Struct { name: Some(named("Self", span)), ty: None, spread: None, fields }, span)
}

/// `if is_case(data, "B") { return Self.B(part<int>(data, "B", 0, 1)?); }` and
/// so on.
fn decode_enum(definition: &TypeItem, span: Span) -> Vec<Statement> {
  let mut statements = Vec::with_capacity(definition.members.len() + 1);
  let mut names = Vec::with_capacity(definition.members.len());
  for variant in &definition.members {
    let at = variant.name.span;
    let count = variant.payload.len();
    names.push(text(label(variant), at));
    let mut value = member(variable("Self", at), &variant.name.text, at);
    let parts = variant.payload.iter().enumerate().map(|(index, ty)| {
      let arguments =
        vec![variable("@data", at), text(label(variant), at), number(index, at), number(count, at)];
      propagate(call("@part", Some(ty.clone()), arguments, at), at)
    });
    if count > 0 {
      value = expression(ExprKind::Call { left: Box::new(value), arguments: parts.collect() }, at);
    }
    let arguments = vec![variable("@data", at), text(label(variant), at)];
    let condition = Condition::Value(call("@is_case", None, arguments, at));
    let body = vec![returns(value, at)];
    let branch = Conditional { condition, body, otherwise: Vec::new() };
    statements.push(statement(StatementKind::If(branch), at));
  }
  let error = call("@no_case", None, vec![variable("@data", span), list(names, span)], span);
  statements.push(statement(StatementKind::Fail(Transfer::Value(error)), span));
  statements
}

/// `encode(this) -> Data` or `static decode(data: Data) -> Self ! DataError`.
fn method(definition: &TypeItem, interface: Derive, owner: Name, span: Span) -> FunctionNode {
  let encode = interface == Derive::Encode;
  let (parameter, result, error) = if encode {
    let this = Parameter { name: named("this", span), ty: None, fallback: None };
    (this, type_name("@Data", span), None)
  } else {
    let data = Parameter { name: named("@data", span), ty: Some(type_name("@Data", span)), fallback: None };
    (data, type_name("Self", span), Some(type_name("@DataError", span)))
  };
  let body = if encode {
    let value =
      if definition.is_struct { encode_struct(definition, span) } else { encode_enum(definition, span) };
    vec![returns(value, span)]
  } else if definition.is_struct {
    vec![returns(decode_struct(definition, span), span)]
  } else {
    decode_enum(definition, span)
  };
  FunctionNode {
    name: named(if encode { "encode" } else { "decode" }, span),
    owner: Some(owner),
    is_static: !encode,
    is_private: false,
    is_native: false,
    is_async: false,
    is_parallel: false,
    is_generator: false,
    is_default: false,
    is_required: false,
    first: span,
    generics: Vec::new(),
    parameters: vec![parameter],
    yields: None,
    result: Some(result),
    error,
    body,
    after: span,
  }
}

/// The header of the impl and its method. The fields of the type decide the
/// code.
pub(crate) fn derive(definition: &TypeItem, interface: Derive, span: Span) -> [Item; 2] {
  let wanted = type_name(if interface == Derive::Encode { "@Encode" } else { "@Decode" }, span);
  let target = Name { span, after: span, ..definition.name.clone() };
  // Every type parameter needs the same interface.
  let generics = definition.generics.iter().map(|source| {
    let mut bounds = source.bounds.clone();
    bounds.push(wanted.clone());
    TypeParameter { name: source.name.clone(), bounds }
  });
  let generics = generics.collect();
  let function = method(definition, interface, target.clone(), span);
  let header = Impl { target, is_list: false, is_readonly: false, generics, interface: Some(wanted) };
  [
    Item { start: span, exported: false, kind: ItemKind::Impl(header) },
    Item { start: span, exported: false, kind: ItemKind::Function(Rc::new(function)) },
  ]
}

/// The names of std/data that the code uses.
pub(crate) fn derive_import() -> Import {
  let names = [
    "@Data",
    "@DataError",
    "@Encode",
    "@Decode",
    "@encoded",
    "@object",
    "@list",
    "@tag",
    "@field",
    "@part",
    "@is_case",
    "@no_case",
  ];
  let names = names.iter().map(|local| {
    let name = local.trim_start_matches('@');
    ImportedName { name: named(name, Span::default()), local: named(local, Span::default()) }
  });
  Import { path: named("std/data", Span::default()), names: names.collect(), module: Module::Builtin }
}
