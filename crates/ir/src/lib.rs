//! Typed stack code with structured regions. The checker writes it and a
//! backend reads it without looking at the syntax tree.
//!
//! A type is a number of `peak_bytecode::program::types`, or `FIRST_ENUM` plus
//! a position in `Module::types`. Slots count from the first one of the
//! function.

use std::rc::Rc;

use peak_bytecode::program::{Test, Type};
use peak_source::Span;

pub type Region = Vec<Instruction>;

/// Positions in the tables of the module.
pub type FunctionId = u32;
pub type VariableId = u32;
pub type BoxId = u32;
pub type Slot = u32;

#[derive(Clone, Debug)]
pub struct Instruction {
  pub span: Span,
  /// The result, or the type that each operation explains.
  pub ty: Type,
  pub op: Op,
}

/// An operator of two numbers of the same type, which is the one of the
/// instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arithmetic {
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comparison {
  Equal,
  Different,
  Less,
  LessEqual,
  Greater,
  GreaterEqual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
  pub slot: Slot,
  /// Set at the top level. It becomes global when a function uses it.
  pub variable: Option<VariableId>,
  /// Set in a variable that can change.
  pub shared: Option<BoxId>,
}

/// A local variable, or one captured by an anonymous function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
  Slot(Slot),
  /// Position in the record of captured values.
  Captured(u32),
}

/// An event that a running test tells the runner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
  Waiting,
  Started,
  Passed,
  Skipped,
  NoCase,
}

/// How a block that must stop started: assert.stops or assert.fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expectation {
  Stop,
  Error,
}

#[derive(Clone, Debug)]
pub struct ForeignCall {
  /// The file of the library.
  pub library: Rc<str>,
  pub symbol: Rc<str>,
  /// The type of each parameter of C, or `None` for an `out`.
  pub parameters: Vec<Option<Type>>,
  /// C also gives a value of its own.
  pub returns: bool,
  pub is_parallel: bool,
  /// It works in another thread, and the event loop goes on.
  pub is_async: bool,
  /// A bit for each parameter with a pointer that only one thread can use.
  pub held: u32,
}

#[derive(Clone, Debug)]
pub enum Op {
  /// The bits of the number. A literal above the i64 range has an entry in
  /// the table of the checker, because only a u64 can hold it.
  Integer {
    number: i64,
    large: Option<u32>,
  },
  /// The text is exact, because it can become a decimal.
  Real {
    value: f64,
    text: Rc<str>,
  },
  Decimal(Rc<str>),
  Text(Rc<str>),
  Boolean(bool),
  Unit,
  Drop,
  Duplicate,

  /// Unopened, it gives the record that holds a shared variable.
  Get {
    place: Place,
    unopened: bool,
  },
  /// The first value of a variable.
  Set(Place),
  Assign(Place),
  Move(Place),
  /// Reads a captured value.
  Capture {
    index: u32,
    shared: Option<BoxId>,
    unopened: bool,
  },
  /// Goes before the value of an assignment to a variable that may be shared.
  Box {
    holder: Holder,
    shared: BoxId,
  },

  /// The fields in the order in which the source gives them.
  Struct {
    order: Vec<u32>,
  },
  Field(u32),
  SetField(u32),
  Variant(u32),
  /// The value inside a variant that a test already found. Another one stops.
  Payload(u32),

  Call(FunctionId),
  /// Calls the value below its arguments.
  CallReference {
    arguments: u32,
  },
  Method,
  Closure(FunctionId),
  Native(Rc<str>),
  /// Calls a function of C. The type is what the whole call gives.
  Foreign(Rc<ForeignCall>),
  /// Puts the arguments in the order of the parameters.
  Arrange {
    order: Vec<u32>,
  },
  Return,

  /// The rest of the function is a task, and the caller gets it. `unheard`
  /// takes its result if it failed and nobody awaited it.
  Begin {
    unheard: Option<FunctionId>,
  },
  Await,
  /// A cancellation of this task also takes the one on the stack, which stays.
  Own,
  /// The next `Await` cannot be cut.
  Hold,
  /// Like `Await`, but gives None if the task has to leave. The type is the
  /// Option. What follows a None ends in `Leave`.
  AwaitOpen,
  /// Ends a task that someone cancelled.
  Leave,
  /// A task without code, for a Promise.
  Pending,
  /// Gives a result to a task without code, and whether it was the first one.
  Settle {
    unheard: Option<FunctionId>,
  },
  /// Takes a task and the error that it gives from now on. The type is the task
  /// that ends when the other has left.
  Cancel,
  /// Takes the arguments of a function, which runs in another thread. Waits for
  /// it and gives its result, or why it has none. The type is that `Result`.
  Launch(FunctionId),
  /// The list on the stack never changes again, nor what it has inside.
  Freeze,
  /// Changes the value for a copy of it, with everything inside. What never
  /// changes stays the same, unless the copy has to change.
  Copy {
    thaws: bool,
  },
  /// The start or the end of something that closes, so that a cancellation does
  /// not leave a loop inside.
  Guard(bool),
  /// What a shared cell does. The type is the one of its result.
  Cell(CellOp),
  /// As `Begin`, for a generator: nothing runs until someone asks for a value.
  Generate {
    waits: bool,
    /// It also gives a last value.
    output: bool,
  },
  /// Keeps the last value of a generator, which ends after it.
  Output,
  /// Takes the task of that value, and gives `Some` if the generator has ended.
  Outcome,
  /// Gives a value to who asked for it. Then a bool: false to close and leave.
  Yield,
  /// Takes the task of a generator that does not wait and gives its next value.
  Resume,
  /// Closes one that does not wait.
  Retire,
  /// The task of the next value of one that waits, or of its closing.
  Advance {
    closes: bool,
  },
  /// Waits for some milliseconds.
  Pause,
  /// The microseconds since the program started.
  Now,
  /// Asks the host for an operation: its name, numbers, texts and bytes. The
  /// reply replaces what the three lists have.
  Host {
    waits: bool,
  },
  /// Ends the main code with an exit status.
  Finish,

  If {
    body: Region,
    otherwise: Region,
  },
  /// The type is the payload, or `EMPTY` without one.
  IfVariant {
    tag: u32,
    slot: Slot,
    body: Region,
    otherwise: Region,
  },
  Match(Vec<VariantCase>),
  MatchValue {
    slot: Slot,
    cases: Vec<ValueCase>,
  },
  And(Region),
  Or(Region),

  Loop(Region),
  Range {
    slot: Slot,
    number: Type,
    inclusive: bool,
    body: Region,
  },
  /// The characters or bytes of a text. `kind` is the operand of the bytecode.
  Each {
    slot: Slot,
    kind: u8,
    body: Region,
  },
  EachItem {
    slot: Slot,
    body: Region,
  },
  /// Leaves the loop if the value is false.
  Test,
  Break(u32),
  Continue(u32),

  Unwrap,
  UnwrapOption,
  Propagate,
  /// The slot receives the error.
  Recover {
    slot: Option<Slot>,
    body: Region,
  },

  List {
    count: u32,
  },
  Fill,
  Index,
  IndexArray,
  IndexKeep,
  SetIndex,
  /// `list` is the type of the element.
  ListMethod {
    method: u32,
    list: Type,
  },
  TextMethod(u32),

  ReadLine,
  Write,
  WriteError,

  Selected {
    first: u32,
    count: u32,
  },
  Case,
  Title,
  Event(Event),
  Assert,
  Stops {
    kind: Expectation,
    body: Region,
  },
  Prints(Region),

  Arithmetic(Arithmetic),
  Compare {
    operator: Comparison,
    operand: Type,
  },
  Negate,
  BitNot,
  Not,
  Concat(u32),
  Convert {
    from: Type,
  },
  ConvertChecked {
    from: Type,
  },
  Wrap {
    from: Type,
  },
  Parse,
  Format(Type),
  Hash(Type),
}

/// The numbers are the ones of the bytecode. Each comment has what it takes,
/// after the cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellOp {
  /// A limit, to make a cell with an empty queue.
  Queue = 0,
  /// A value, to make a cell that only one task at a time can change.
  Keep = 1,
  /// A value. Waits for room, and gives false if the queue is closed.
  Put = 2,
  /// Waits for a value.
  Take = 3,
  /// A time. Gives a `Result` with the time if there was no value.
  TakeBefore = 4,
  Shut = 5,
  /// Waits until nobody has the value.
  Hold = 6,
  /// The new value.
  Release = 7,
  Read = 8,
  /// The values of all the entries, in a list.
  Values = 9,
  /// An operation and two numbers.
  Count = 10,
  /// Waits for a free place.
  Enter = 11,
  Leave = 12,
  /// To make a cell whose entries are a list.
  List = 13,
  /// To make a cell whose entries are a table.
  Table = 14,
  /// A key. Gives a number that changes with the entry, or 0 without one.
  Stamp = 15,
  /// A key. Gives the value of its entry.
  Find = 16,
  /// A key, a stamp, a new value and how much the length grows. Gives false
  /// if the entry has another stamp.
  Swap = 17,
  /// A value, for the end of the list.
  Push = 18,
  /// Takes out the last value of the list.
  Pop = 19,
  /// How many things it has.
  Length = 20,
  /// Takes out all the entries.
  Clear = 21,
  /// The queue breaks when the thread that runs this ends.
  Own = 22,
  /// Another queue. The first one closes if the other breaks.
  Follow = 23,
  /// A value, which takes the place of the first one if there is no room.
  /// Gives how many went away, or -1 if the queue is closed.
  Force = 24,
}

impl Op {
  /// The variable of the top level that it reads or writes.
  pub fn variable(&self) -> Option<VariableId> {
    match self {
      Self::Get { place, .. } | Self::Set(place) | Self::Assign(place) | Self::Move(place) => place.variable,
      _ => None,
    }
  }

  pub fn regions(&self) -> Vec<&[Instruction]> {
    match self {
      Self::If { body, otherwise } | Self::IfVariant { body, otherwise, .. } => vec![body, otherwise],
      Self::Match(cases) => cases.iter().map(|case| &*case.body).collect(),
      Self::MatchValue { cases, .. } => cases.iter().flat_map(|case| [&*case.test, &*case.body]).collect(),
      Self::And(body) | Self::Or(body) | Self::Loop(body) | Self::Prints(body) => vec![body],
      Self::Range { body, .. }
      | Self::Each { body, .. }
      | Self::EachItem { body, .. }
      | Self::Recover { body, .. }
      | Self::Stops { body, .. } => vec![body],
      _ => Vec::new(),
    }
  }

  pub fn regions_mut(&mut self) -> Vec<&mut Region> {
    match self {
      Self::If { body, otherwise } | Self::IfVariant { body, otherwise, .. } => vec![body, otherwise],
      Self::Match(cases) => cases.iter_mut().map(|case| &mut case.body).collect(),
      Self::MatchValue { cases, .. } => {
        cases.iter_mut().flat_map(|case| [&mut case.test, &mut case.body]).collect()
      }
      Self::And(body) | Self::Or(body) | Self::Loop(body) | Self::Prints(body) => vec![body],
      Self::Range { body, .. }
      | Self::Each { body, .. }
      | Self::EachItem { body, .. }
      | Self::Recover { body, .. }
      | Self::Stops { body, .. } => vec![body],
      _ => Vec::new(),
    }
  }
}

#[derive(Clone, Debug)]
pub struct VariantCase {
  pub tag: u32,
  /// Set only when the variant has a payload.
  pub slot: Option<Slot>,
  pub body: Region,
}

#[derive(Clone, Debug)]
pub struct ValueCase {
  /// Gives a bool. Empty in the arm of the rest.
  pub test: Region,
  pub body: Region,
}

/// Views and types with unknown parts exist only in the checker.
#[derive(Clone, Debug)]
pub enum ModuleType {
  Hidden,
  /// The VM sees no difference with this other type, which has a lower number.
  Same(Type),
  Struct(Vec<Type>),
  /// A struct that never changes, nor what it has inside.
  Frozen(Vec<Type>),
  /// `EMPTY` in the variants without a payload.
  Enum(Vec<Type>),
  Option(Vec<Type>),
  Result(Vec<Type>),
  Method {
    function: FunctionId,
    bound: bool,
  },
  List(Type),
  Array {
    element: Type,
    length: u32,
  },
  /// What it gives.
  Task(Type),
  /// What it takes and then what it returns.
  Function(Vec<Type>),
}

#[derive(Clone, Debug)]
pub struct Function {
  pub parameters: Vec<Type>,
  pub result: Type,
  pub body: Region,
  /// A generic function. Only its versions are in the program.
  pub skipped: bool,
  /// One if it reserved a slot for captured values and has none.
  pub first_slot: Slot,
}

/// A variable of the top level.
#[derive(Clone, Copy, Debug, Default)]
pub struct Variable {
  /// Position among the global ones, if a function uses it.
  pub global: Option<u32>,
}

/// A variable that a function captures and that changes afterwards lives in a
/// record, so that both see the same value. Others are copied.
#[derive(Clone, Copy, Debug, Default)]
pub struct BoxInfo {
  /// The type of the record, if the variable is shared.
  pub record: Option<Type>,
}

#[derive(Debug, Default)]
pub struct Module {
  pub types: Vec<ModuleType>,
  pub functions: Vec<Function>,
  pub variables: Vec<Variable>,
  pub boxes: Vec<BoxInfo>,
  /// Types by global index.
  pub globals: Vec<Type>,
  pub tests: Vec<Test>,
  pub main: Region,
  /// Shown paths by the file number of a span.
  pub files: Vec<String>,
}
