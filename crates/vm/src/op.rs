//! The instructions that the machine runs, decoded once from the bytecode
//! with their jumps resolved.

use std::num::NonZeroU32;
use std::sync::OnceLock;

use peak_bytecode::list::ListOperation;
use peak_bytecode::program::Native;
use peak_bytecode::text::TextOperation;
use peak_bytecode::verify::Foreign;

use crate::exec::foreign::ForeignCode;

/// What a shared cell does. The verifier has what each one takes and gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CellStep {
  Queue,
  Keep,
  Put,
  /// Whether it only waits some time.
  Take {
    limited: bool,
  },
  Shut,
  Hold,
  Release,
  Read,
  Values,
  Count,
  Enter,
  Leave,
  List,
  Table,
  Stamp,
  Find,
  Swap,
  Push,
  Pop,
  Length,
  Clear,
  Own,
  Follow,
  Force,
}

/// `level` counts the regions of the bytecode around the code that the
/// instruction starts, inside its function. A target is an index of `ops`.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Op {
  Int(i64),
  Bool(bool),
  /// A constant, which is also the index of its object.
  Text(u32),
  Nil,
  /// The order of the fields starts at `start` of the layouts.
  Record {
    start: u32,
    count: u8,
    local: bool,
    frozen: bool,
  },
  SetField(u32),
  GetField(u32),
  Payload(u32),
  Variant {
    tag: u8,
    payload: bool,
  },
  Method {
    function: u32,
    bound: bool,
  },
  Closure {
    function: u32,
    captured: bool,
  },
  Call {
    function: u32,
    level: u16,
  },
  CallValue {
    count: u32,
    level: u16,
  },
  Return,
  /// `unheard` is a function plus one, or zero.
  Begin {
    unheard: u32,
  },
  Await,
  Own,
  Hold,
  AwaitOpen,
  Leave,
  Pending,
  Settle {
    unheard: u32,
  },
  Cancel,
  Pause,
  Now,
  Host {
    waits: bool,
  },
  Finish,
  Launch(u32),
  Freeze,
  Copy {
    thaws: bool,
  },
  Guard(bool),
  Cell(CellStep),
  Generate {
    waits: bool,
    output: bool,
  },
  Output,
  Outcome,
  Yield,
  Resume,
  Retire,
  Advance {
    closes: bool,
  },
  Try,
  Jump(u32),
  JumpIfNot {
    target: u32,
    level: u16,
  },
  /// `binding` is a slot plus one.
  IfVariant {
    tag: u8,
    binding: Option<NonZeroU32>,
    target: u32,
    level: u16,
  },
  Match {
    table: u32,
    level: u16,
  },
  Check {
    level: u16,
  },
  /// Copies the subject of a match with values to its slot.
  Bind(u32),
  Test(u32),
  /// Moves the subject to its slot for the last time.
  Unbind(u32),
  And {
    end: u32,
    level: u16,
  },
  Or {
    end: u32,
    level: u16,
  },
  Catch {
    binding: Option<NonZeroU32>,
    end: u32,
    level: u16,
  },
  Unwrap {
    option: bool,
  },
  Forever {
    level: u16,
  },
  Repeat {
    body: u32,
    level: u16,
  },
  Range {
    inclusive: bool,
    unsigned: bool,
  },
  RangeNext {
    slot: u32,
    body: u32,
    level: u16,
  },
  ListLoop,
  ListNext {
    slot: u32,
    body: u32,
    level: u16,
  },
  TextLoop,
  TextNext {
    slot: u32,
    body: u32,
    level: u16,
    bytes: bool,
  },
  Break {
    distance: u8,
    target: u32,
  },
  Continue {
    distance: u8,
    target: u32,
  },
  BreakIfNot(u32),
  Expect {
    error: bool,
    level: u16,
    end: u32,
  },
  EndExpect,
  Capture {
    level: u16,
  },
  EndCapture,
  Native(u32),
  /// Calls a function of C.
  Foreign(u32),
  NewList(u32),
  /// `length` is zero for a list.
  FillList {
    length: u32,
  },
  ListMethod {
    method: ListOperation,
    element: u32,
  },
  ListGet,
  ListTake,
  ListPeek,
  ListSet,
  TextMethod(TextOperation),
  Dup,
  Drop,
  Arrange {
    start: u32,
    count: u8,
  },
  Hash(u8),
  Add,
  Subtract,
  Multiply,
  /// `Int` and `Add` or `Subtract` together.
  AddInt(i64),
  SubtractInt(i64),
  /// `Compare` and `JumpIfNot` together.
  CompareJump {
    mask: u8,
    target: u32,
    level: u16,
  },
  Operate {
    kind: u8,
    operator: u8,
  },
  /// The orders that are true: less in bit 0, equal in bit 1 and greater in
  /// bit 2.
  Compare(u8),
  Not,
  Convert {
    from: u8,
    to: u8,
  },
  Wrap(u8),
  Parse(u8),
  Format(u8),
  Concat(u32),
  ReadLine,
  Write {
    error: bool,
  },
  Store(u32),
  Load(u32),
  Take(u32),
  Global(u32),
  SetGlobal(u32),
  InTest {
    first: u32,
    last: u32,
  },
  Event(u8),
  AssertFail,
  NextCase,
  Title,
  /// The end of the main code.
  Halt,
  /// The end of a function, which verified code never reaches.
  Missing,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FunctionCode {
  pub entry: u32,
  pub parameters: u32,
  pub slots: u32,
  pub operands: usize,
}

#[derive(Debug)]
pub(crate) struct MatchArm {
  /// `MAX_MEMBERS` takes every variant.
  pub tag: u32,
  pub binding: Option<NonZeroU32>,
  pub target: u32,
}

#[derive(Debug, Default)]
pub(crate) struct MatchTable {
  pub arms: Vec<MatchArm>,
  pub end: u32,
}

#[derive(Default)]
pub(crate) struct Code {
  pub ops: Vec<Op>,
  /// Offset in the bytecode of each instruction, for error messages.
  pub offsets: Vec<u32>,
  pub constants: Vec<Box<[u8]>>,
  pub functions: Vec<FunctionCode>,
  pub main: FunctionCode,
  /// Field numbers of records and positions of arguments.
  pub layouts: Vec<u8>,
  pub matches: Vec<MatchTable>,
  pub natives: Vec<&'static Native>,
  /// The calls of C and their offsets, until `link` finds the functions.
  pub calls: Vec<(u32, Foreign)>,
  pub foreigns: Vec<ForeignCode>,
  /// The global variables that each function can use, once someone asks.
  pub reached: Vec<OnceLock<Vec<u32>>>,
}

#[cfg(test)]
mod tests {
  #[test]
  fn sizes() {
    assert!(size_of::<super::Op>() <= 16);
    assert!(size_of::<crate::value::Value>() <= 24);
  }
}
