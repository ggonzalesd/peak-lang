//! The tree records syntax only. The checker resolves names and types.

use std::borrow::Cow;
use std::fmt;
use std::rc::Rc;

use peak_source::Span;

pub type Text = Rc<str>;

/// The `after` span is the token that follows, where some type errors point.
#[derive(Clone, Debug)]
pub struct Name {
  pub text: Text,
  pub span: Span,
  pub after: Span,
}

/// A field of a struct or a variant of an enum.
#[derive(Clone, Debug)]
pub struct Member {
  pub name: Name,
  /// Absent in variants.
  pub ty: Option<TypeNode>,
  /// Types of the values of a variant.
  pub payload: Vec<TypeNode>,
  pub is_private: bool,
  pub readonly: bool,
  /// Its name in other formats, if it has another one.
  pub label: Option<Text>,
  /// The type of a field as the program wrote it.
  pub written: Text,
  pub notes: Vec<Note>,
}

/// The use of a decorator, such as `@column(primary: true)`.
#[derive(Clone, Debug)]
pub struct Note {
  pub name: Name,
  pub arguments: Vec<Expr>,
  /// The closing parenthesis, or the name.
  pub close: Span,
  pub after: Span,
}

#[derive(Clone, Debug)]
pub struct TypeParameter {
  pub name: Name,
  /// `<readonly T>`: only a type that never changes.
  pub is_readonly: bool,
  /// `<...A>`: a list of types.
  pub is_pack: bool,
  pub bounds: Vec<TypeNode>,
}

#[derive(Clone, Debug)]
pub struct TypeNode {
  /// The name of the type. Other kinds have their first token, or an empty text
  /// where they start.
  pub name: Name,
  pub kind: TypeKind,
  /// Fields after `readonly` in a view of a struct.
  pub frozen: Vec<Name>,
}

#[derive(Clone, Debug)]
pub enum TypeKind {
  /// `int`, `User` or `Box<int>`.
  Name {
    arguments: Vec<TypeNode>,
  },
  /// `Option<T>`, `Result<T, E>`, or the `T ! E` inside `Task` and `Option`.
  Family {
    arguments: Vec<TypeNode>,
  },
  /// The `...A` of `fn(...A) -> R`.
  Spread(Box<TypeNode>),
  /// `struct { x: int }` or `record { x: int }`.
  Shape {
    is_record: bool,
    fields: Vec<Member>,
  },
  Tuple {
    values: Vec<Member>,
  },
  /// A length makes it an array.
  List {
    element: Box<TypeNode>,
    length: Option<u64>,
  },
  /// `readonly User`, `readonly T[]` or `readonly fn()`.
  Readonly(Box<TypeNode>),
  Function {
    parameters: Vec<TypeNode>,
    result: Box<TypeNode>,
    error: Option<Box<TypeNode>>,
  },
}

#[derive(Clone, Debug)]
pub struct FieldValue {
  pub name: Name,
  pub value: Expr,
}

/// Statements followed by an optional value. A body without braces has only
/// the value.
#[derive(Clone, Debug)]
pub struct Body {
  pub start: Span,
  pub close: Span,
  pub statements: Vec<Statement>,
  pub value: Option<Box<Expr>>,
}

/// A value of a match, or every one from first to last.
#[derive(Clone, Debug)]
pub struct ValuePattern {
  pub first: Expr,
  pub last: Option<Expr>,
  pub inclusive: bool,
}

#[derive(Clone, Debug)]
pub struct Pattern {
  pub start: Span,
  pub kind: PatternKind,
}

#[derive(Clone, Debug)]
pub enum PatternKind {
  /// `3 | 5..8`.
  Values(Vec<ValuePattern>),
  /// `.Some(value)` or `Color.Red`. The open span follows the variant.
  Variant { qualifier: Option<Name>, variant: Name, bindings: Vec<PartPattern>, open: Span },
  /// `("GET" | "HEAD", path)`.
  Tuple(Vec<PartPattern>),
  /// The pattern `_` of everything without an arm.
  Rest,
}

/// What is inside the pattern of a tuple or of a variant.
#[derive(Clone, Debug)]
pub enum PartPattern {
  Values(Vec<ValuePattern>),
  /// A new variable, or `_`.
  Name(Name),
  /// The pattern of a variant or of a tuple.
  Nested(Box<Pattern>),
}

/// Variants joined with `|` have an arm each and share the body.
#[derive(Clone, Debug)]
pub struct Arm {
  pub pattern: Pattern,
  pub body: Rc<Body>,
}

/// The value after the equals sign of a parameter is a function without
/// parameters that gives it.
#[derive(Clone, Debug)]
pub struct Parameter {
  pub name: Name,
  /// Absent for the receiver or if the context gives it.
  pub ty: Option<TypeNode>,
  /// `body: from Body` also takes what `From` can change into it.
  pub converts: bool,
  /// `@column: Option<Column>`, which asks for what a decorator gave.
  pub is_note: bool,
  pub fallback: Option<Rc<FunctionNode>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOperator {
  Negate,
  Not,
  BitNot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOperator {
  Add,
  Subtract,
  Multiply,
  Divide,
  Remainder,
  BitAnd,
  BitOr,
  BitXor,
  ShiftLeft,
  ShiftRight,
  And,
  Or,
  Equal,
  Different,
  Less,
  LessEqual,
  Greater,
  GreaterEqual,
}

#[derive(Clone, Debug)]
pub struct Expr {
  /// First token.
  pub start: Span,
  /// The operator or the opening delimiter.
  pub mark: Span,
  /// The next token.
  pub after: Span,
  /// The closing delimiter, if it has one.
  pub close: Span,
  /// The offset where the last token ends, or zero if the program did not write it.
  pub end: u32,
  pub kind: ExprKind,
}

impl Expr {
  /// From the first token to the last one.
  pub fn whole(&self) -> Span {
    let length = self.end.saturating_sub(self.start.offset).max(self.start.length);
    Span { length, ..self.start }
  }
}

#[derive(Clone, Debug)]
pub enum ExprKind {
  /// The number is the magnitude.
  Integer {
    number: u64,
    negative: bool,
  },
  /// With its text, which is exact.
  Float(f64, Text),
  Character(char),
  Text(Text),
  /// Texts and expressions in order.
  Interpolation(Vec<Expr>),
  Boolean(bool),
  Unary {
    operator: UnaryOperator,
    value: Box<Expr>,
  },
  /// A name with its type arguments, if they are written.
  Name {
    name: Name,
    ty: Option<Box<TypeNode>>,
  },
  /// A type before a dot, such as `int[]` in `int[].filled(3, 0)`.
  Type(Box<TypeNode>),
  /// Without a name it is `struct { ... }` or `record { ... }`.
  Struct {
    is_record: bool,
    name: Option<Name>,
    ty: Option<Box<TypeNode>>,
    /// The value after `...`, which gives the fields that are not written.
    spread: Option<Box<Expr>>,
    fields: Vec<FieldValue>,
  },
  Mock {
    interface: Box<TypeNode>,
    fields: Vec<FieldValue>,
  },
  Tuple(Vec<Expr>),
  List(Vec<Expr>),
  /// `[value; count]`.
  Fill {
    value: Box<Expr>,
    count: Box<Expr>,
  },
  Match {
    value: Box<Expr>,
    arms: Vec<Arm>,
  },
  Lambda(Box<Lambda>),
  /// `{ ... }` where a value goes.
  Block(Body),
  /// `using name = value { ... }`. Without a body, the rest of the block.
  Using {
    name: Name,
    value: Box<Expr>,
    body: Option<Body>,
  },
  /// `f(...values)`, which gives each one as an argument.
  Spread {
    value: Box<Expr>,
  },
  /// An argument with a name.
  Named {
    name: Name,
    value: Box<Expr>,
  },
  // The next ones continue the expression in left.
  Member {
    left: Box<Expr>,
    name: Name,
    ty: Option<Box<TypeNode>>,
  },
  Index {
    left: Box<Expr>,
    index: Box<Expr>,
  },
  Call {
    left: Box<Expr>,
    arguments: Vec<Expr>,
  },
  Await {
    left: Box<Expr>,
  },
  Unwrap {
    left: Box<Expr>,
  },
  Propagate {
    left: Box<Expr>,
  },
  Catch {
    left: Box<Expr>,
    name: Option<Name>,
    body: Body,
  },
  Binary {
    operator: BinaryOperator,
    left: Box<Expr>,
    right: Box<Expr>,
  },
}

/// Long chains such as `1 + 1 + 1` nest their left side without any limit, so
/// it is dropped in a loop.
impl Drop for Expr {
  fn drop(&mut self) {
    let mut next = take_left(&mut self.kind);
    while let Some(mut left) = next {
      next = take_left(&mut left.kind);
    }
  }
}

fn take_left(kind: &mut ExprKind) -> Option<Box<Expr>> {
  match std::mem::replace(kind, ExprKind::Boolean(false)) {
    ExprKind::Member { left, .. }
    | ExprKind::Index { left, .. }
    | ExprKind::Call { left, .. }
    | ExprKind::Await { left }
    | ExprKind::Unwrap { left }
    | ExprKind::Propagate { left }
    | ExprKind::Catch { left, .. }
    | ExprKind::Binary { left, .. } => Some(left),
    other => {
      *kind = other;
      None
    }
  }
}

#[derive(Clone, Debug)]
pub struct Lambda {
  pub is_async: bool,
  pub parameters: Vec<Parameter>,
  /// `(...values) =>`: the last parameter takes all that is left, together.
  pub has_rest: bool,
  pub result: Option<TypeNode>,
  /// `-> from Response`, for what it returns.
  pub converts_result: bool,
  pub error: Option<TypeNode>,
  pub body: Body,
}

pub type Block = Vec<Statement>;

/// What an assignment, a let or a return receives.
#[derive(Clone, Debug)]
pub enum Transfer {
  Value(Expr),
  /// `move name`.
  Move(Name),
}

#[derive(Clone, Debug)]
pub enum Binding {
  One(Name),
  /// `(a, b)`, for the values of a tuple. With the place where it starts.
  Tuple(Span, Vec<Binding>),
  /// `{ name, age: years }`, for some fields of a struct.
  Fields(Span, Vec<(Name, Binding)>),
}

impl Binding {
  /// Every variable, also the ones that are `_`.
  pub fn names(&self) -> Vec<&Name> {
    match self {
      Self::One(name) => vec![name],
      Self::Tuple(_, parts) => parts.iter().flat_map(Self::names).collect(),
      Self::Fields(_, parts) => parts.iter().flat_map(|(_, part)| part.names()).collect(),
    }
  }

  pub fn declares(&self, name: &str) -> bool {
    self.names().iter().any(|found| &*found.text == name)
  }

  pub fn span(&self) -> Span {
    match self {
      Self::One(name) => name.span,
      Self::Tuple(start, _) | Self::Fields(start, _) => *start,
    }
  }
}

impl fmt::Display for Binding {
  fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
    let join = |parts: Vec<String>| parts.join(", ");
    match self {
      Self::One(name) => write!(out, "{}", name.text),
      Self::Tuple(_, parts) => write!(out, "({})", join(parts.iter().map(Self::to_string).collect())),
      Self::Fields(_, parts) => {
        let parts = parts.iter().map(|(field, part)| match part {
          Self::One(name) if name.text == field.text => name.text.to_string(),
          _ => format!("{}: {part}", field.text),
        });
        write!(out, "{{ {} }}", join(parts.collect()))
      }
    }
  }
}

#[derive(Clone, Debug)]
pub struct Statement {
  pub start: Span,
  pub kind: StatementKind,
}

#[derive(Clone, Debug)]
pub enum StatementKind {
  Let(Let),
  /// Without an operator it is a plain assignment.
  Assign {
    target: Expr,
    operator: Option<BinaryOperator>,
    mark: Span,
    value: Transfer,
  },
  /// The mark is the token after the expression.
  Expression {
    value: Expr,
    mark: Span,
  },
  Return(Option<Transfer>),
  Fail(Transfer),
  Yield(Transfer),
  If(Conditional),
  Loop(Loop),
  Break(Option<Name>),
  Continue(Option<Name>),
  Test(Box<TestNode>),
  /// `assert.stops(...) { }` and the like.
  Expect {
    value: Expr,
    body: Block,
  },
}

#[derive(Clone, Debug)]
pub struct Let {
  pub binding: Binding,
  pub constant: bool,
  pub exported: bool,
  pub ty: Option<TypeNode>,
  pub value: Transfer,
}

#[derive(Clone, Debug)]
pub struct Conditional {
  pub condition: Condition,
  pub body: Block,
  /// An `else if` is a block with one statement.
  pub otherwise: Block,
}

#[derive(Clone, Debug)]
pub enum Condition {
  Value(Expr),
  /// `if let Some(x) = value`.
  Pattern {
    pattern: Pattern,
    value: Expr,
  },
}

#[derive(Clone, Debug)]
pub struct Loop {
  pub label: Option<Name>,
  pub kind: LoopKind,
  pub body: Block,
}

/// What a `for` does with each item before its body, as in
/// `for line.await? in lines`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Lap {
  /// The `await`.
  pub waits: Option<Span>,
  pub unwraps: Option<(Span, Unwraps)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unwraps {
  /// `?`
  Propagates,
  /// `!`
  Stops,
  /// A `yield*`: only if the items can fail, and then as `?`.
  Delegates,
}

#[derive(Clone, Debug)]
pub enum LoopKind {
  Forever,
  While(Expr),
  Range {
    name: Name,
    first: Expr,
    last: Expr,
    inclusive: bool,
  },
  /// `for item in items` or `for (index, item) in items`.
  Each {
    binding: Binding,
    lap: Lap,
    value: Expr,
  },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestKind {
  Normal,
  Skip,
  Only,
  Todo,
  Failing,
  /// A describe. Its body has tests.
  Group,
}

#[derive(Clone, Debug)]
pub struct TestNode {
  pub kind: TestKind,
  /// As written, with the {values} of a name with cases.
  pub name: Text,
  pub reason: Option<Text>,
  pub stops: Option<Text>,
  /// In milliseconds.
  pub timeout: Option<u32>,
  pub title: Expr,
  /// Of `skip_if`.
  pub condition: Option<Expr>,
  /// The loop after `for`. Its body is empty and the test runs in its place.
  pub cases: Option<Loop>,
  pub cases_start: Span,
  pub body: Block,
}

/// Where a function of C is, and what it takes that its call does not give.
#[derive(Clone, Debug)]
pub struct Foreign {
  /// As the program wrote it.
  pub library: Name,
  /// The file of the library, such as `libsqlite3.so.0`.
  pub file: Text,
  pub symbol: Text,
  /// Whether each parameter of C is an `out`, whose value is in the result.
  pub outs: Vec<bool>,
  /// C also gives a value of its own.
  pub returns: bool,
  /// The library lets any thread call it.
  pub is_parallel: bool,
}

#[derive(Clone, Debug)]
pub struct FunctionNode {
  pub name: Name,
  /// The type before the dot in `fn User.greet`, or the target of the impl.
  pub owner: Option<Name>,
  pub is_static: bool,
  pub is_private: bool,
  pub is_native: bool,
  /// A call starts a task.
  pub is_async: bool,
  /// Its task runs in another thread, with its own memory.
  pub is_parallel: bool,
  /// Its body gives values with `yield`.
  pub is_generator: bool,
  /// Gives the default value of a parameter.
  pub is_default: bool,
  /// An interface asks for it without a body.
  pub is_required: bool,
  /// Token after the opening parenthesis, or the first one of a default value.
  pub first: Span,
  /// A function of C, which is also native.
  pub foreign: Option<Foreign>,
  pub generics: Vec<TypeParameter>,
  pub parameters: Vec<Parameter>,
  /// The type of each `yield`. Only a generator has it.
  pub yields: Option<TypeNode>,
  /// A generator without it has no last value.
  pub result: Option<TypeNode>,
  /// `-> from Response`, for what it returns.
  pub converts_result: bool,
  pub error: Option<TypeNode>,
  pub body: Block,
  pub after: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Module {
  /// Names known by the compiler, such as console.
  Builtin,
  /// Position in the tree.
  File(u32),
}

#[derive(Clone, Debug)]
pub struct Item {
  pub start: Span,
  pub exported: bool,
  pub kind: ItemKind,
}

#[expect(clippy::large_enum_variant, reason = "most items are large, so a box would not save memory")]
#[derive(Clone, Debug)]
pub enum ItemKind {
  Import(Import),
  Type(TypeItem),
  Alias {
    name: Name,
    generics: Vec<TypeParameter>,
    target: TypeNode,
  },
  Function(Rc<FunctionNode>),
  Impl(Impl),
  Interface {
    name: Name,
    generics: Vec<TypeParameter>,
    methods: Vec<Rc<FunctionNode>>,
    /// No method changes its receiver.
    is_readonly: bool,
  },
  /// `macro json: data { ... }`. Each part is a function of the file, such as
  /// `#json.list`.
  Macro {
    name: Name,
    parts: Vec<Text>,
  },
  /// `derive for Encode { ... }`. Each part is a function of the file, such as
  /// `@Encode.field`.
  Derive {
    interface: Name,
  },
  /// `decorator column(this: Field) -> Column { ... }`. Its function is
  /// `@column`, and the place is the type of `this`.
  Decorator {
    name: Name,
    place: TypeNode,
  },
  Statement(Statement),
}

#[derive(Clone, Debug)]
pub struct Import {
  pub path: Name,
  /// For a space, the ones that the file uses, such as `math.pow`.
  pub names: Vec<ImportedName>,
  /// The name that goes before the others, as in `import "std/math" as math;`.
  pub space: Option<Name>,
  /// `import "path";` takes the exported impls and no names.
  pub only_impls: bool,
  /// Set after parsing, when the module is loaded.
  pub module: Module,
}

#[derive(Clone, Debug)]
pub struct ImportedName {
  pub name: Name,
  /// The name in this file.
  pub local: Name,
}

/// A struct, a record or an enum.
#[derive(Clone, Debug)]
pub struct TypeItem {
  pub name: Name,
  pub generics: Vec<TypeParameter>,
  pub is_struct: bool,
  /// A struct that is a `record`: it never changes, at any depth.
  pub is_record: bool,
  /// A pointer of C, which only C makes.
  pub is_extern: bool,
  /// A pointer that several threads can have.
  pub is_parallel: bool,
  pub members: Vec<Member>,
  /// The interfaces of its `@derive`.
  pub derives: Vec<Name>,
  pub notes: Vec<Note>,
}

#[derive(Clone, Debug)]
pub struct Impl {
  pub generics: Vec<TypeParameter>,
  /// The name of the target, or a text such as `T[]`.
  pub target: Name,
  pub ty: TypeNode,
  pub interface: Option<TypeNode>,
  /// The program can write its own one in place of this.
  pub is_default: bool,
  /// No method changes its receiver, so a readonly one has them too.
  pub is_readonly: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Script {
  pub items: Vec<Item>,
  /// Name of a std module, or of one of its files.
  pub library: Option<Text>,
  /// The package of the file. Empty without a peak.toml.
  pub package: String,
}

impl Script {
  /// The std module that programs import, which can have several files: the one
  /// of `std/http/request.peak` is `std/http`.
  pub fn std_module(&self) -> Option<&str> {
    let library = self.library.as_deref()?;
    let folder = library.strip_suffix(".peak").and_then(|file| file.rsplit_once('/'));
    Some(folder.map_or(library, |(folder, _)| folder))
  }
}

/// Modules with the imported ones first. The prelude has no code that runs, so
/// it can follow the main script.
#[derive(Debug, Default)]
pub struct Tree {
  pub scripts: Vec<Script>,
  /// The module that every file knows.
  pub prelude: usize,
  /// Shown paths by the file number of a span.
  pub files: Vec<String>,
  /// The text of each file. Empty if it cannot be read.
  pub texts: Vec<Cow<'static, str>>,
}
