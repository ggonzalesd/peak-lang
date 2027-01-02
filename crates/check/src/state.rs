//! Everything that the checker knows while it reads a program.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use peak_bytecode::program::{FindNative, Test, Type};
use peak_ir::{BoxId, FunctionId, Region, VariableId};
use peak_source::Span;
use peak_syntax::ast::{self, Expr, FunctionNode, Item, Module, Text, Tree};

use crate::notes::Note;
use crate::offers::Offers;
use crate::recovery::Problems;

/// Positions in the tables of the checker.
pub(crate) type GenericId = usize;
pub(crate) type InterfaceId = usize;
pub(crate) type ImplId = usize;
/// Position in `Checker::bound_lists`.
pub(crate) type BoundsId = usize;
/// Group zero means that nobody knows where the record comes from.
pub(crate) type GroupId = usize;

/// The declarations live in the tree. A default method and the versions of a
/// generic function share the same node.
pub(crate) type Node<'t> = &'t FunctionNode;

/// An interface with its type arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Bound {
  pub interface: InterfaceId,
  pub arguments: Vec<Type>,
}

/// A type parameter, what it stands for and what it has to implement.
#[derive(Clone, Debug)]
pub(crate) struct ScopeEntry {
  pub name: Text,
  pub declared: Span,
  pub ty: Type,
  /// Only a type that never changes can take its place.
  pub is_readonly: bool,
  /// A list of types. What takes its place is a tuple of any length.
  pub is_pack: bool,
  /// Copies of a scope share the list, so they see the bounds added later.
  pub bounds: BoundsId,
}

pub(crate) type Scope = Rc<Vec<ScopeEntry>>;

/// Who wrote a function: the program, or the compiler for one type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Build {
  Written,
  Equal,
  Describe,
  /// The `Display` of a tuple, an `Option` or a `Result`.
  Show,
  /// The texts of the fields, for `console.table`.
  Cells,
  Differ,
  Hash,
  Mock,
  /// Stops with the error of a task that nobody awaited.
  Unheard,
  /// What a parallel function runs in the other thread.
  Body,
  Lambda,
}

/// The code being checked. A function that is not in the table yet waits in
/// `Checker::pending`: an anonymous one gets its number when its body ends, a
/// declared one after its signature, and the `Self` of an impl never does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Active {
  Function(FunctionId),
  Pending(usize),
}

#[derive(Clone, Debug)]
pub(crate) struct Function<'t> {
  pub name: Text,
  /// Absent in the ones that the compiler writes.
  pub node: Option<Node<'t>>,
  /// The generic function of a version. It is checked once with unknown types.
  /// None if it is its own origin.
  pub origin: Option<FunctionId>,
  pub scope: Scope,
  /// Some type is still unknown.
  pub is_abstract: bool,
  pub module: Module,
  /// Item index, which decides the globals it can see.
  pub position: usize,
  /// `EMPTY` in an anonymous function until its first value.
  pub result: Type,
  pub owner: Type,
  /// The impl that declares it.
  pub implementation: Option<ImplId>,
  /// The function that gives each default value.
  pub defaults: Vec<Option<FunctionId>>,
  /// The method of the interface that it implements.
  pub contract: Option<Node<'t>>,
  /// Unbound and bound method reference types.
  pub references: [Type; 2],
  /// By field of the owner. An anonymous function has none: its writes go to
  /// the declared function around it.
  pub writes: Vec<bool>,
  pub writes_in: Option<FunctionId>,
  pub fresh_result: bool,
  pub receiver: bool,
  pub restricted: bool,
  /// An anonymous one with `-> from`. The others have it in their node.
  pub converts: bool,
  pub fallible: bool,
  /// Its result is a task.
  pub is_async: bool,
  /// It gives values with `yield`. Whether it can wait.
  pub generator: Option<bool>,
  pub parameters: Vec<Type>,
  pub body: Region,
  /// Functions can call later ones, so their effects are combined after
  /// checking every body.
  pub calls: Vec<FunctionId>,
  pub receiver_calls: Vec<FunctionId>,
  pub fresh_calls: Vec<FunctionId>,
  pub uses_shared: bool,
  pub stores_reference: bool,
  /// Last global that must exist before a call.
  pub needs: Option<VariableId>,
  pub build: Build,
  /// Its body has an error, so its versions are not checked.
  pub is_damaged: bool,
  /// Of the operator that needs a built function.
  pub span: Span,
  /// The code around an anonymous function. None in main code.
  pub outer: Option<Active>,
  /// One if an anonymous function captures nothing.
  pub first_slot: u32,
}

/// A field, a variant or an element.
#[derive(Clone, Debug, Default)]
pub(crate) struct Variant {
  pub name: Option<Text>,
  /// Several values, or a value that would nest without end, are stored in a
  /// record. Then the payload is that record and `parts` has their types.
  pub payload: Type,
  pub parts: Vec<Type>,
  pub boxed: bool,
  pub restricted: bool,
  pub readonly: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
  Enum,
  Option,
  Result,
  Record,
  Method {
    function: FunctionId,
    bound: bool,
  },
  /// The only member is the element.
  List,
  Array {
    length: u32,
  },
  /// The members are what it takes and then what it returns.
  Function,
  /// The only member is what `.await` gives.
  Task,
  /// A type parameter.
  Parameter,
  /// The `...A` of `fn(...A) -> R`, where nobody knows its types yet. It is only
  /// a member of a function, and the only member is `A`.
  Spread,
}

/// Anonymous records, lists, functions and method references have no name.
///
/// A view has no members of its own: `Checker::members` reads the ones of its
/// base, which can still change after the view is made.
#[derive(Clone, Debug)]
pub(crate) struct Definition {
  pub name: Option<Text>,
  pub module: Module,
  pub kind: Kind,
  pub members: Vec<Variant>,
  /// Tags needed by a value, when it is known.
  pub depth: Option<u32>,
  pub visiting: bool,
  /// A view of another type adds permissions but keeps its layout.
  pub base: Option<Type>,
  /// A `record`: nothing in it can change, at any depth.
  pub is_record: bool,
  /// The parameter `A` of `<...A>`.
  pub is_pack: bool,
  /// A pointer of C.
  pub is_extern: bool,
  /// A `parallel struct`: several threads can have it. Nothing in it can change
  /// without order, or C answers for that.
  pub is_parallel: bool,
  pub tracking_receiver: bool,
  /// `readonly User`: a view that freezes everything, at any depth.
  pub is_readonly: bool,
  /// Its `readonly` view, if something has asked for it.
  pub readonly: Option<Type>,
  /// An enum with something inside that can change.
  pub changes: bool,
  /// By member, in a view. `readonly T[]` is a view that freezes its element.
  pub frozen: Vec<bool>,
  /// A version of a generic type with its arguments.
  pub generic: Option<GenericId>,
  pub arguments: Vec<Type>,
  /// Contains a type parameter.
  pub is_abstract: bool,
  /// Types inside types.
  pub nesting: u32,
}

/// A name of another module, already resolved to its declaration.
#[derive(Clone, Debug)]
pub(crate) struct Import {
  pub local: Text,
  pub name: Text,
  pub module: Module,
}

/// A struct, enum or alias with type parameters.
#[derive(Clone, Debug)]
pub(crate) struct Generic<'t> {
  pub item: &'t Item,
  pub module: Module,
  /// Each name stands for an unknown type.
  pub scope: Scope,
  /// The parameters that are the type of something inside its values.
  pub held: Vec<bool>,
  /// The version with unknown types. An alias has none.
  pub this: Option<Type>,
  pub resolving: bool,
}

/// Its scope starts with Self, an unknown type that implements the interface.
#[derive(Clone, Debug)]
pub(crate) struct Interface<'t> {
  pub item: &'t Item,
  pub module: Module,
  pub scope: Scope,
  pub this: Type,
}

#[derive(Clone, Debug)]
pub(crate) struct Implementation<'t> {
  /// Absent in the one of a mock.
  pub item: Option<&'t Item>,
  /// The version with unknown types if it is generic.
  pub target: Type,
  pub scope: Scope,
  /// Absent in the impl of a type on its own.
  pub interface: Option<InterfaceId>,
  pub arguments: Vec<Type>,
  /// It adds methods to a type of another file.
  pub extension: bool,
  /// The same impl, for the readonly version of its type.
  pub is_twin: bool,
  pub is_default: bool,
  /// It took the place of a default one.
  pub replaces: bool,
}

/// A type that implements an interface for the tests.
#[derive(Clone, Debug)]
pub(crate) struct Mock {
  pub interface: InterfaceId,
  pub arguments: Vec<Type>,
  /// By method. The others keep their default body.
  pub answered: Vec<bool>,
  pub ty: Type,
}

/// Bounds of the types written before every impl is known.
#[derive(Clone, Debug)]
pub(crate) struct BoundCheck {
  pub wanted: Scope,
  pub arguments: Vec<Type>,
  pub first: usize,
  pub scope: Scope,
  pub span: Span,
}

#[derive(Clone, Debug)]
pub(crate) struct LoopState {
  pub label: Option<Text>,
  pub has_break: bool,
}

/// A variable of the top level.
#[derive(Clone, Debug)]
pub(crate) struct Variable {
  pub name: Text,
  pub declared: Span,
  /// Position among the global ones, once a function uses it.
  pub global: Option<u32>,
  pub ty: Type,
  pub order: usize,
  pub position: usize,
  pub module: Module,
  pub constant: bool,
  pub exported: bool,
}

/// Why a variable cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Invalid {
  Moved,
  LiveAlias,
  /// Its declaration failed.
  Unknown,
}

#[derive(Clone, Debug)]
pub(crate) struct Local {
  pub name: Text,
  /// Where the program names it. Without a line, the compiler made it.
  pub declared: Span,
  pub ty: Type,
  pub group: GroupId,
  pub invalid: Option<Invalid>,
  /// Why it cannot be reassigned.
  pub fixed: Option<&'static str>,
  pub loop_depth: usize,
  pub module: Module,
  /// Set at the top level only.
  pub variable: Option<VariableId>,
  /// Set in a variable that can change.
  pub shared: Option<BoxId>,
}

/// A variable that can change and what happens to it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct BoxState {
  pub captured: bool,
  pub assigned: bool,
  pub shared: bool,
  pub value: Type,
  /// The record that holds it, if it is shared.
  pub record: Option<Type>,
}

/// An anonymous function being checked. The variables of the code around it
/// are the ones before `base`. The frames are a stack.
#[derive(Clone, Debug)]
pub(crate) struct Frame {
  pub base: usize,
  pub loop_depth: usize,
  /// Positions in `locals`.
  pub captured: Vec<usize>,
}

/// The records of captured values. Their types depend on later assignments.
#[derive(Clone, Debug)]
pub(crate) struct Environment {
  pub ty: Type,
  pub boxes: Vec<Option<BoxId>>,
  /// The name of each one, and its type with what it cannot change.
  pub values: Vec<(Text, Type)>,
}

/// Tracks a fresh record across aliases and bound methods. It has no owner
/// until a variable receives the record.
#[derive(Clone, Debug, Default)]
pub(crate) struct Ownership {
  pub loop_depth: usize,
  pub escaped: bool,
  pub owned: bool,
  /// The record is fresh only if the result of this function is.
  pub producer: Option<FunctionId>,
  /// Functions that borrowed the record.
  pub loans: Vec<FunctionId>,
  /// Top-level variables that held it.
  pub holders: Vec<VariableId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Requirement {
  Fresh(FunctionId),
  Loan(FunctionId),
  Holders(GroupId),
  /// The field that the method cannot write.
  Write(FunctionId, usize),
  /// The number of variables initialized.
  Globals(FunctionId, usize),
}

/// A condition that depends on functions checked later.
#[derive(Clone, Debug)]
pub(crate) struct Deferred {
  pub requirement: Requirement,
  pub span: Span,
  pub name: Text,
}

/// A number written only with literals takes the type that its context needs.
/// It covers the instructions of the current region from `first` to `last`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Literal {
  pub constant: bool,
  pub first: usize,
  /// One past the last instruction.
  pub last: usize,
}

/// The last comparison, if a function did it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Compared {
  pub ty: Type,
  /// Position in the region after the instructions of the right side.
  pub values: usize,
}

/// An integer that only fits in u64. It is an error if it stays an int.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LargeLiteral {
  pub span: Span,
  pub is_integer: bool,
}

/// The members, calls and other parts that continue an expression, from the
/// first one. `next` is the first that nobody consumed.
#[derive(Clone, Debug)]
pub(crate) struct Chain<'t> {
  pub nodes: Vec<&'t Expr>,
  pub next: usize,
}

/// What a name of a type parameter list is called when several of the
/// functions share it: the methods of lists, Option, Result and Task.
#[derive(Clone, Debug, Default)]
pub(crate) struct Family {
  pub scope: Option<Scope>,
  pub this: Type,
}

/// Where an alias is in its resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Progress {
  Pending,
  Resolving,
  Resolved(Type),
}

#[derive(Clone, Debug)]
pub(crate) struct Alias<'t> {
  pub name: &'t ast::Name,
  pub node: &'t ast::TypeNode,
  pub module: Module,
  pub progress: Progress,
}

/// Which ways out a statement has: it can go on, return, break or continue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Exits {
  pub falls: bool,
  pub returns: bool,
  pub breaks: bool,
  pub continues: bool,
}

impl Exits {
  pub const NONE: Self = Self { falls: false, returns: false, breaks: false, continues: false };
  pub const FALLS: Self = Self { falls: true, ..Self::NONE };
  pub const RETURNS: Self = Self { returns: true, ..Self::NONE };
  pub const BREAKS: Self = Self { breaks: true, ..Self::NONE };
  pub const CONTINUES: Self = Self { continues: true, ..Self::NONE };

  /// The ways out of either of two branches.
  pub fn or(self, other: Self) -> Self {
    Self {
      falls: self.falls || other.falls,
      returns: self.returns || other.returns,
      breaks: self.breaks || other.breaks,
      continues: self.continues || other.continues,
    }
  }

  /// The ways out of a statement that runs after this code.
  pub fn then(self, next: Self) -> Self {
    Self { falls: false, ..self }.or(next)
  }
}

pub(crate) struct Checker<'t> {
  pub tree: &'t Tree,
  pub find_native: FindNative,
  /// Names are looked up from this one.
  pub module: Module,
  /// By position of the module in the tree.
  pub imports: Vec<Vec<Import>>,
  /// The modules that each module imports in some number of steps.
  pub reachable: Vec<Vec<bool>>,
  /// The modules whose impls come with an import of each module.
  pub given: Vec<Vec<u32>>,

  pub types: Vec<Definition>,
  pub types_ready: bool,
  pub aliases: Vec<Alias<'t>>,
  pub generics: Vec<Generic<'t>>,
  /// Type parameters of the code being checked.
  pub scope: Scope,
  /// The interfaces that each type parameter has to implement.
  pub bound_lists: Vec<Vec<Bound>>,
  pub instantiating: u32,
  /// Versions of generic records and readonly lists whose types are not
  /// checked yet, and where the program writes them.
  pub unproved: Vec<(Type, Span, Module)>,
  /// Readonly types that the program writes, until it is known what closes.
  pub unfrozen: Vec<(Type, Span, Module)>,
  /// The types are only being read to know which enums can change.
  pub scouting: bool,
  /// Readonly types whose members are not known yet.
  pub incomplete: Vec<Type>,
  pub families: [Family; 5],
  /// While it reads the type of an impl, where its outer name is. The names
  /// inside can be parameters that nobody declared.
  pub target: Option<Span>,

  pub interfaces: Vec<Interface<'t>>,
  pub implementations: Vec<Implementation<'t>>,
  pub bound_checks: Vec<BoundCheck>,
  pub impls_ready: bool,
  /// The impl of the methods being declared.
  pub declaring: Option<ImplId>,
  pub mocks: Vec<Mock>,

  pub functions: Vec<Function<'t>>,
  /// The functions with each name, in order.
  pub named_functions: HashMap<Text, Vec<FunctionId>>,
  /// Functions that are not in the table yet, as a stack.
  pub pending: Vec<Function<'t>>,
  /// None in main code.
  pub active: Option<Active>,

  pub region: Region,
  pub locals: Vec<Local>,
  pub variables: Vec<Variable>,
  /// The variables used by functions.
  pub globals: Vec<VariableId>,
  pub boxes: Vec<BoxState>,
  pub frames: Vec<Frame>,
  pub environments: Vec<Environment>,
  pub block_level: u32,
  pub item_position: usize,

  pub loops: Vec<LoopState>,
  /// A test cannot leave the loop over its cases.
  pub loop_floor: usize,
  /// What each `using` around the code closes, and the first one of the
  /// current function.
  pub closers: Vec<crate::using::Closer>,
  pub closer_floor: usize,
  /// The `.await` whose value a `using` is going to close.
  pub opening: Option<Span>,

  pub tests: Vec<Test>,
  pub test_depth: u32,
  /// The code belongs to a test or to a describe.
  pub testing: bool,

  pub groups: Vec<Ownership>,
  /// Where the last value comes from.
  pub origin: GroupId,
  pub move_floor: usize,
  pub deferred: Vec<Deferred>,
  /// The bodies of the parallel functions, and the functions that wait for them.
  pub bodies: Vec<(FunctionId, FunctionId)>,
  /// The functions that became a `readonly fn`, whether they keep a value, and
  /// where.
  pub readonly_functions: Vec<(FunctionId, bool, Span)>,
  pub type_map: crate::type_map::TypeMapFields,
  /// Some function is parallel.
  pub parallel: bool,

  /// `EMPTY` if the context does not ask for a type.
  pub expected: Type,
  pub literal: Literal,
  pub compared: Option<Compared>,
  /// A function of the program took part in the last equality.
  pub custom_equal: bool,
  pub large_literals: Vec<LargeLiteral>,
  pub problems: Problems,
  /// What each name means, if someone asked for it.
  pub notes: Option<RefCell<Vec<Note>>>,
  /// Loops over a generator whose output nobody can read.
  pub lost_outputs: Vec<Span>,
  /// Each `map` whose function gives no value.
  pub empty_lists: Vec<Span>,
  /// The variables with a task that can fail, if someone asked for the notes.
  pub fallible_tasks: Vec<peak_syntax::ast::Name>,
  /// The names of each `let` and `const`, if someone asks for the notes.
  pub declared: Vec<peak_syntax::ast::Name>,
  /// Which values of the last tuple are tasks that only the tuple has.
  pub owned_parts: Vec<bool>,
  /// What can go at the cursor, if the program has one.
  pub offers: RefCell<Offers>,
}
