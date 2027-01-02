//! Turns verified bytecode into the instructions of the machine. It follows
//! the regions of the bytecode, which the verifier limits to 64 levels.

mod control;

use std::collections::{BTreeSet, HashSet};
use std::num::NonZeroU32;
use std::sync::OnceLock;

use peak_bytecode::list::ListOperation;
use peak_bytecode::number;
use peak_bytecode::program::{PAYLOAD, Type, types};
use peak_bytecode::text::TextOperation;
use peak_bytecode::verify::{Function, TypeKind, Verified};

use crate::exec::foreign::ForeignCode;
use crate::op::{CellStep, Code, FunctionCode, Op};

/// Verified code that the decoder cannot read.
pub(crate) type Decoded<T = ()> = Result<T, &'static str>;

const BROKEN: &str = "The code cannot be decoded";

struct Decoder<'a> {
  verified: &'a Verified,
  bytes: &'a [u8],
  /// Position of the next byte.
  pc: usize,
  /// Offset of the instruction that is being decoded.
  at: u32,
  level: u16,
  code: Code,
  /// Index of the last instruction that a jump goes to, which cannot join the
  /// one before it.
  label: usize,
  loops: Vec<control::Loop>,
}

pub(crate) fn decode(verified: &Verified) -> Decoded<Code> {
  let mut decoder = Decoder {
    verified,
    bytes: &verified.program().code,
    pc: 0,
    at: 0,
    level: 0,
    code: Code { natives: verified.natives().to_vec(), ..Code::default() },
    label: 0,
    loops: Vec::new(),
  };
  for function in verified.functions() {
    let entry = decoder.function(function, Op::Missing)?;
    decoder.code.functions.push(entry);
  }
  decoder.code.main = decoder.function(verified.main(), Op::Halt)?;
  decoder.code.reached = decoder.code.functions.iter().map(|_| OnceLock::new()).collect();
  Ok(decoder.code)
}

impl Code {
  /// Opens the libraries of C, so that a missing one stops the program before
  /// it starts. The error has the offset of who needs it.
  pub fn link(&mut self) -> Result<(), (u32, String)> {
    for (offset, call) in self.calls.drain(..) {
      self.foreigns.push(ForeignCode::find(&call).map_err(|reason| (offset, reason))?);
    }
    Ok(())
  }

  /// The global variables that a function names, or what it calls. The ones of a
  /// function value go with the value.
  pub fn globals_of(&self, function: u32) -> &[u32] {
    let found = self.reached.get(function as usize);
    found.map_or(&[], |found| found.get_or_init(|| reached_globals(self, function)))
  }
}

fn reached_globals(code: &Code, function: u32) -> Vec<u32> {
  let (mut globals, mut seen, mut left) = (BTreeSet::new(), HashSet::from([function]), vec![function]);
  while let Some(function) = left.pop() {
    let Some(entry) = code.functions.get(function as usize).map(|code| code.entry as usize) else { continue };
    for op in code.ops.iter().skip(entry).take_while(|op| !matches!(op, Op::Missing)) {
      let called = match *op {
        Op::Global(global) => {
          globals.insert(global);
          continue;
        }
        Op::Call { function, .. }
        | Op::Method { function, .. }
        | Op::Closure { function, .. }
        | Op::Launch(function) => function,
        // One more than the function, or zero.
        Op::Begin { unheard } | Op::Settle { unheard } if unheard > 0 => unheard - 1,
        _ => continue,
      };
      if seen.insert(called) {
        left.push(called);
      }
    }
  }
  globals.into_iter().collect()
}

impl Decoder<'_> {
  fn function(&mut self, function: &Function, last: Op) -> Decoded<FunctionCode> {
    let entry = self.here()?;
    self.pc = function.start;
    self.level = 0;
    self.until(function.end)?;
    self.emit(last);
    Ok(FunctionCode {
      entry,
      parameters: u32::try_from(function.parameters.len()).map_err(|_| BROKEN)?,
      slots: function.slots,
      operands: function.operands,
    })
  }

  fn until(&mut self, end: usize) -> Decoded {
    while self.pc < end {
      self.at = u32::try_from(self.pc).map_err(|_| BROKEN)?;
      let op = self.byte()?;
      self.instruction(op)?;
    }
    Ok(())
  }

  fn here(&self) -> Decoded<u32> {
    u32::try_from(self.code.ops.len()).map_err(|_| BROKEN)
  }

  /// Adds an instruction of the current offset. Returns its index.
  fn emit(&mut self, op: Op) -> usize {
    if self.label != self.code.ops.len()
      && let (Some(last), Some(offset)) = (self.code.ops.last_mut(), self.code.offsets.last_mut())
      && let Some(both) = fuse(*last, op)
    {
      // Only the second one can fail.
      *last = both;
      *offset = self.at;
      return self.code.ops.len() - 1;
    }
    self.code.ops.push(op);
    self.code.offsets.push(self.at);
    self.code.ops.len() - 1
  }

  fn byte(&mut self) -> Decoded<u8> {
    let byte = *self.bytes.get(self.pc).ok_or(BROKEN)?;
    self.pc += 1;
    Ok(byte)
  }

  fn raw(&mut self) -> Decoded<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
      let byte = self.byte()?;
      value |= u64::from(byte & 127) << shift;
      if byte < 128 {
        return Ok(value);
      }
    }
    Err(BROKEN)
  }

  fn operand(&mut self) -> Decoded<u32> {
    u32::try_from(self.raw()?).map_err(|_| BROKEN)
  }

  fn small(&mut self) -> Decoded<u8> {
    u8::try_from(self.operand()?).map_err(|_| BROKEN)
  }

  /// The end of a part that its length precedes.
  fn end(&mut self) -> Decoded<usize> {
    let size = self.operand()? as usize;
    self.pc.checked_add(size).ok_or(BROKEN)
  }

  /// A binding operand is zero without a payload and slot + 1 otherwise.
  fn binding(&mut self) -> Decoded<Option<NonZeroU32>> {
    Ok(NonZeroU32::new(self.operand()?))
  }

  fn member(&self, kind: Type, index: usize) -> Decoded<Type> {
    let info = self.verified.type_info(kind).ok_or(BROKEN)?;
    info.members.get(index).copied().ok_or(BROKEN)
  }

  fn type_kind(&self, kind: Type) -> Decoded<TypeKind> {
    self.verified.type_info(kind).map(|info| info.kind).ok_or(BROKEN)
  }

  fn basic(&mut self) -> Decoded<u8> {
    self.small()
  }

  fn instruction(&mut self, op: u8) -> Decoded {
    let decoded = match op {
      b'N' | b'i' | b'R' | b'S' => self.constant(op)?,
      b'F' => self.record()?,
      b'w' => Op::SetField(self.operand()?),
      b'f' => Op::GetField(self.operand()?),
      PAYLOAD => Op::Payload(self.operand()?),
      b'Z' | b'M' | b'z' | b'k' | b'C' => self.value_of_type(op)?,
      b'x' | b'v' | b'y' | b'Y' | b'p' | b'e' | b'q' => self.number_instruction(op)?,
      b'O' | b'0' | b'#' | b'"' | b'@' | b'(' => self.collection(op)?,
      b'd' => self.arrange()?,
      b'$' => Op::Concat(self.operand()?),
      b'V' | b's' => Op::Store(self.operand()?),
      b'L' => Op::Load(self.operand()?),
      b't' => Op::Take(self.operand()?),
      b'g' => Op::Global(self.operand()?),
      b'h' => Op::SetGlobal(self.operand()?),
      b'3' => Op::InTest { first: self.operand()?, last: self.operand()? },
      b'4' => self.event()?,
      b'U' | b'K' | b'A' | b'J' | b'?' => return self.exit(op),
      b'P' | b'G' | b'H' => return self.repetition(op),
      b':' | b'X' => return self.iteration(op),
      b'I' | b'm' => return self.branch(op),
      b'j' => return self.match_variants(),
      b'.' => return self.match_values(),
      b'c' => return self.fallback(),
      b'a' | b'o' => return self.short_circuit(op),
      b'\'' => {
        let _: u32 = self.operand()?;
        Op::Cancel
      }
      b',' => self.task_step()?,
      b'b' => Op::Begin { unheard: self.operand()? },
      b'8' | b'9' => return self.expect_block(op),
      _ => simple(op)?,
    };
    self.emit(decoded);
    Ok(())
  }

  /// Until a zero.
  fn text_constant(&mut self) -> Decoded<Op> {
    let rest = self.bytes.get(self.pc..).ok_or(BROKEN)?;
    let length = rest.iter().position(|&byte| byte == 0).ok_or(BROKEN)?;
    let text = rest.get(..length).ok_or(BROKEN)?;
    let index = u32::try_from(self.code.constants.len()).map_err(|_| BROKEN)?;
    self.code.constants.push(text.into());
    self.pc += length + 1;
    Ok(Op::Text(index))
  }

  fn constant(&mut self, op: u8) -> Decoded<Op> {
    if op == b'S' {
      return self.text_constant();
    }
    let kind = if op == b'N' { types::INTEGER } else { self.operand()? };
    if kind == types::DECIMAL {
      return self.text_constant();
    }
    if op == b'R' {
      let bytes = self.bytes.get(self.pc..).and_then(|rest| rest.first_chunk::<8>()).ok_or(BROKEN)?;
      self.pc += 8;
      return Ok(Op::Int(i64::from_le_bytes(*bytes)));
    }
    let raw = self.raw()?;
    Ok(Op::Int((raw >> 1).cast_signed() ^ -(raw & 1).cast_signed()))
  }

  fn record(&mut self) -> Decoded<Op> {
    let local = self.verified.is_local_site(self.at as usize);
    let id = self.operand()?;
    let info = self.verified.type_info(id).ok_or(BROKEN)?;
    let (count, frozen) = (info.members.len(), info.frozen);
    let start = u32::try_from(self.code.layouts.len()).map_err(|_| BROKEN)?;
    for _ in 0..count {
      let field = self.small()?;
      self.code.layouts.push(field);
    }
    Ok(Op::Record { start, count: u8::try_from(count).map_err(|_| BROKEN)?, local, frozen })
  }

  fn arrange(&mut self) -> Decoded<Op> {
    let count = self.small()?;
    let start = u32::try_from(self.code.layouts.len()).map_err(|_| BROKEN)?;
    for _ in 0..count {
      let source = self.small()?;
      self.code.layouts.push(source);
    }
    Ok(Op::Arrange { start, count })
  }

  /// Instructions on enums and functions.
  fn value_of_type(&mut self, op: u8) -> Decoded<Op> {
    let first = self.operand()?;
    Ok(match op {
      b'Z' => {
        let tag = self.small()?;
        Op::Variant { tag, payload: self.member(first, tag.into())? != types::EMPTY }
      }
      b'M' => match self.type_kind(first)? {
        TypeKind::Method { function, bound } => Op::Method { function, bound },
        _ => return Err(BROKEN),
      },
      b'z' => {
        let function = self.operand()?;
        let target = self.verified.functions().get(function as usize).ok_or(BROKEN)?;
        let members = self.verified.type_info(first).ok_or(BROKEN)?.members.len();
        Op::Closure { function, captured: target.parameters.len() == members }
      }
      b'k' => Op::CallValue { count: first, level: self.level },
      _ => Op::Call { function: first, level: self.level },
    })
  }

  fn number_instruction(&mut self, op: u8) -> Decoded<Op> {
    Ok(match op {
      b'x' => {
        let kind = self.basic()?;
        Op::Operate { kind, operator: self.byte()? }
      }
      b'v' => Op::Convert { from: self.basic()?, to: self.basic()? },
      b'Y' => {
        let from = self.basic()?;
        let result = self.operand()?;
        let to = u8::try_from(self.member(result, 0)?).map_err(|_| BROKEN)?;
        Op::Convert { from, to }
      }
      b'y' => {
        self.operand()?;
        Op::Wrap(self.basic()?)
      }
      b'p' => {
        let result = self.operand()?;
        let kind = self.member(result, 0)?;
        if !number::is_number(kind) {
          return Err(BROKEN);
        }
        Op::Parse(u8::try_from(kind).map_err(|_| BROKEN)?)
      }
      b'e' => Op::Format(self.basic()?),
      _ => Op::Hash(self.basic()?),
    })
  }

  /// Instructions on lists, texts and natives.
  fn collection(&mut self, op: u8) -> Decoded<Op> {
    Ok(match op {
      b'O' => {
        let method = TextOperation::from_index(self.operand()?).ok_or(BROKEN)?;
        self.operand()?;
        Op::TextMethod(method)
      }
      b'0' => {
        let index = self.operand()?;
        self.pc = self.end()?;
        Op::Native(index)
      }
      b'#' => {
        self.operand()?;
        Op::NewList(self.operand()?)
      }
      b'"' => {
        let id = self.operand()?;
        let length = match self.type_kind(id)? {
          TypeKind::Array { length } => length,
          _ => 0,
        };
        Op::FillList { length }
      }
      b'@' => {
        let method = ListOperation::from_index(self.operand()?).ok_or(BROKEN)?;
        let element = self.operand()?;
        self.operand()?;
        Op::ListMethod { method, element }
      }
      _ => {
        self.operand()?;
        Op::ListGet
      }
    })
  }

  fn task_step(&mut self) -> Decoded<Op> {
    let step: u32 = self.operand()?;
    if step == 26 {
      let found = self.verified.foreign(self.at as usize).ok_or(BROKEN)?;
      self.pc = found.end;
      self.code.calls.push((self.at, found.clone()));
      return Ok(Op::Foreign(u32::try_from(self.code.calls.len() - 1).map_err(|_| BROKEN)?));
    }
    if step == 24 {
      let step: u32 = self.operand()?;
      let _: u32 = self.operand()?;
      return Ok(Op::Cell(cell_step(step)?));
    }
    if matches!(step, 2 | 4 | 19 | 20) {
      let _: u32 = self.operand()?;
    }
    Ok(match step {
      0 => Op::Own,
      1 => Op::Hold,
      2 => Op::AwaitOpen,
      3 => Op::Leave,
      4 => Op::Pending,
      5 => Op::Settle { unheard: self.operand()? },
      6 => Op::Host { waits: false },
      7 => Op::Host { waits: true },
      8 => Op::Finish,
      25 => Op::Now,
      20 => Op::Launch(self.operand()?),
      21 => Op::Freeze,
      27 => Op::Copy { thaws: false },
      28 => Op::Copy { thaws: true },
      22 => Op::Guard(true),
      23 => Op::Guard(false),
      9 => Op::Generate { waits: false, output: false },
      10 => Op::Generate { waits: true, output: false },
      16 => Op::Generate { waits: false, output: true },
      17 => Op::Generate { waits: true, output: true },
      18 => Op::Output,
      19 => Op::Outcome,
      11 => Op::Yield,
      12 => Op::Resume,
      13 => Op::Retire,
      14 => Op::Advance { closes: false },
      15 => Op::Advance { closes: true },
      _ => return Err(BROKEN),
    })
  }

  /// Only the first byte counts, so a longer encoding of an event ends the
  /// program like any event but the start.
  fn event(&mut self) -> Decoded<Op> {
    let first = *self.bytes.get(self.pc).ok_or(BROKEN)?;
    self.operand()?;
    Ok(Op::Event(first))
  }
}

fn cell_step(step: u32) -> Decoded<CellStep> {
  Ok(match step {
    0 => CellStep::Queue,
    1 => CellStep::Keep,
    2 => CellStep::Put,
    3 => CellStep::Take { limited: false },
    4 => CellStep::Take { limited: true },
    5 => CellStep::Shut,
    6 => CellStep::Hold,
    7 => CellStep::Release,
    8 => CellStep::Read,
    9 => CellStep::Values,
    10 => CellStep::Count,
    11 => CellStep::Enter,
    12 => CellStep::Leave,
    13 => CellStep::List,
    14 => CellStep::Table,
    15 => CellStep::Stamp,
    16 => CellStep::Find,
    17 => CellStep::Swap,
    18 => CellStep::Push,
    19 => CellStep::Pop,
    20 => CellStep::Length,
    21 => CellStep::Clear,
    22 => CellStep::Own,
    23 => CellStep::Follow,
    24 => CellStep::Force,
    _ => return Err(BROKEN),
  })
}

fn fuse(first: Op, second: Op) -> Option<Op> {
  Some(match (first, second) {
    (Op::Int(value), Op::Add) => Op::AddInt(value),
    (Op::Int(value), Op::Subtract) => Op::SubtractInt(value),
    (Op::Compare(mask), Op::JumpIfNot { target, level }) => Op::CompareJump { mask, target, level },
    _ => return None,
  })
}

/// Instructions without operands.
fn simple(op: u8) -> Decoded<Op> {
  Ok(match op {
    b'T' | b'B' => Op::Bool(op == b'T'),
    b'n' => Op::Nil,
    b')' => Op::ListTake,
    b'\\' => Op::ListPeek,
    b';' => Op::ListSet,
    b'2' => Op::Dup,
    b'D' => Op::Drop,
    b'l' => Op::Await,
    b'Q' => Op::Pause,
    b'r' => Op::ReadLine,
    b'E' | b'W' => Op::Write { error: op == b'E' },
    b'u' | b'1' => Op::Unwrap { option: op == b'1' },
    b'5' => Op::AssertFail,
    b'6' => Op::NextCase,
    b'7' => Op::Title,
    b'!' => Op::Not,
    b'+' => Op::Add,
    b'-' => Op::Subtract,
    b'*' => Op::Multiply,
    b'/' | b'%' | b'_' | b'&' | b'|' | b'^' | b'`' | b'{' | b'}' => {
      Op::Operate { kind: types::INTEGER as u8, operator: op }
    }
    b'=' => Op::Compare(0b010),
    b'~' => Op::Compare(0b101),
    b'<' => Op::Compare(0b001),
    b'>' => Op::Compare(0b100),
    b'[' => Op::Compare(0b011),
    b']' => Op::Compare(0b110),
    _ => return Err(BROKEN),
  })
}
