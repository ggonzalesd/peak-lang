//! The state of the verifier and the loop over the instructions of a region.

use std::collections::HashMap;

use super::{Foreign, Function, TypeInfo, TypeKind, lookup};
use crate::program::{FindNative, MAX_BLOCKS, Native, PAYLOAD, Type, types};

// Possible exits from a region. Branches can have more than one.
pub(super) const FALLTHROUGH: u8 = 1;
pub(super) const RETURNED: u8 = 2;
pub(super) const BROKEN: u8 = 4;
pub(super) const CONTINUED: u8 = 8;

pub(super) type Check<T = ()> = Result<T, &'static str>;

#[derive(Clone, Copy, Default)]
pub(super) struct Slot {
  pub kind: Type,
  /// Instruction that created the record that it may hold alone.
  pub site: Option<usize>,
}

pub(super) struct Verifier<'a> {
  pub code: &'a [u8],
  /// Offset of the error.
  pub offset: usize,
  pub find_native: FindNative,
  pub types: Vec<TypeInfo>,
  pub functions: Vec<Function>,
  pub globals: Vec<Type>,
  pub natives: Vec<&'static Native>,
  pub local_sites: Vec<bool>,
  /// By the offset of their instruction.
  pub foreigns: HashMap<usize, Foreign>,
  pub stack: Vec<Type>,
  slots: Vec<Slot>,
  /// Leaving a region undoes the slots it initialized.
  changes: Vec<usize>,
  /// Of the function that is being checked.
  used_slots: u32,
  operands: usize,
  /// Where the function that is being checked starts.
  pub entry: usize,
  /// The type of the last value of a generator.
  pub output: Option<Type>,
  pub has_break: [bool; MAX_BLOCKS as usize],
}

/// A branch, a body or a whole function.
pub(super) struct Region {
  pub pc: usize,
  pub end: usize,
  /// Depth of the operand stack where it starts.
  pub base: usize,
  pub exits: u8,
  /// Site of the record that the next V stores.
  pub candidate: Option<usize>,
  pub result: Type,
  pub level: u32,
  pub loops: u32,
}

/// What a new region takes from the code around it.
#[derive(Clone, Copy)]
pub(super) struct Context {
  pub result: Type,
  pub level: u32,
  pub loops: u32,
}

impl Region {
  /// The context of a region inside this one.
  pub fn inner(&self) -> Context {
    Context { result: self.result, level: self.level + 1, loops: self.loops }
  }
}

impl<'a> Verifier<'a> {
  pub fn new(code: &'a [u8], find_native: FindNative) -> Self {
    Self {
      code,
      offset: 0,
      find_native,
      types: Vec::new(),
      functions: Vec::new(),
      globals: Vec::new(),
      natives: Vec::new(),
      // Every initialized slot takes at least one byte of code.
      local_sites: vec![false; code.len()],
      foreigns: HashMap::new(),
      stack: Vec::new(),
      slots: vec![Slot::default(); code.len()],
      changes: Vec::new(),
      used_slots: 0,
      operands: 0,
      entry: 0,
      output: None,
      has_break: [false; MAX_BLOCKS as usize],
    }
  }

  /// Checks every table and body. Returns the main code.
  pub fn program(&mut self) -> Check<Function> {
    // Offsets and counts are 32 bits in the machine.
    if u32::try_from(self.code.len()).is_err() {
      return Err("Out of memory");
    }
    let mut pc = 0;
    self.type_table(&mut pc)?;
    self.function_table(&mut pc)?;
    self.global_table(&mut pc)?;
    for index in 0..self.functions.len() {
      let mut function = std::mem::take(self.functions.get_mut(index).ok_or("Unknown function")?);
      // The body can call itself, so its signature stays in the table.
      let signature = Function { parameters: function.parameters.clone(), ..function.clone() };
      if let Some(entry) = self.functions.get_mut(index) {
        *entry = signature;
      }
      self.function(&mut function, 1)?;
      if let Some(entry) = self.functions.get_mut(index) {
        *entry = function;
      }
    }
    let mut main = Function { start: pc, end: self.code.len(), ..Function::default() };
    self.function(&mut main, 0)?;
    Ok(main)
  }

  fn function(&mut self, function: &mut Function, level: u32) -> Check {
    self.used_slots = 0;
    self.operands = 0;
    self.entry = function.start;
    self.output = None;
    for (slot, &kind) in function.parameters.iter().enumerate() {
      let slot = u32::try_from(slot).map_err(|_| "Invalid parameter")?;
      if !self.initialize(slot, kind, None) {
        return Err("Invalid parameter");
      }
    }
    let context = Context { result: function.result, level, loops: 0 };
    let exits = self.region(function.start, function.end, context, types::EMPTY)?;
    if level != 0 && exits & FALLTHROUGH != 0 {
      return Err("Missing return");
    }
    self.undo(0);
    function.slots = self.used_slots;
    function.operands = self.operands;
    Ok(())
  }

  pub fn info(&self, kind: Type) -> Option<&TypeInfo> {
    lookup(&self.types, kind)
  }

  pub fn kind(&self, kind: Type) -> Option<TypeKind> {
    self.info(kind).map(|info| info.kind)
  }

  pub fn member(&self, kind: Type, index: usize) -> Option<Type> {
    self.info(kind)?.members.get(index).copied()
  }

  pub fn valid_type(&self, kind: Type) -> bool {
    (types::INTEGER..=types::DECIMAL).contains(&kind) || kind == types::VOID || self.info(kind).is_some()
  }

  pub fn initialize(&mut self, slot: u32, kind: Type, site: Option<usize>) -> bool {
    let Some(entry) = self.slots.get_mut(slot as usize) else { return false };
    if entry.kind != types::EMPTY {
      return false;
    }
    *entry = Slot { kind, site };
    self.changes.push(slot as usize);
    self.used_slots = self.used_slots.max(slot + 1);
    true
  }

  /// An initialized variable.
  pub fn slot(&self, slot: u32) -> Option<Slot> {
    self.slots.get(slot as usize).copied().filter(|slot| slot.kind != types::EMPTY)
  }

  pub fn valid_slot(&self, slot: u32) -> bool {
    (slot as usize) < self.code.len()
  }

  pub fn saved(&self) -> usize {
    self.changes.len()
  }

  pub fn undo(&mut self, count: usize) {
    while self.changes.len() > count {
      let slot = self.changes.pop().and_then(|slot| self.slots.get_mut(slot));
      if let Some(slot) = slot {
        *slot = Slot::default();
      }
    }
  }

  pub fn push(&mut self, kind: Type) {
    self.stack.push(kind);
    self.operands = self.operands.max(self.stack.len());
  }

  /// Takes an operand of this region.
  pub fn pop(&mut self, region: &Region, message: &'static str) -> Check<Type> {
    if self.stack.len() <= region.base {
      return Err(message);
    }
    self.stack.pop().ok_or(message)
  }

  /// Takes an operand of this region, which has to be of this type.
  pub fn expect(&mut self, region: &Region, kind: Type, message: &'static str) -> Check {
    if self.pop(region, message)? != kind {
      return Err(message);
    }
    Ok(())
  }

  pub fn depth(&self, region: &Region) -> usize {
    self.stack.len().saturating_sub(region.base)
  }

  pub fn last(&self, region: &Region, count: usize, message: &'static str) -> Check<&[Type]> {
    if self.depth(region) < count {
      return Err(message);
    }
    self.stack.get(self.stack.len() - count..).ok_or(message)
  }

  pub fn top(&self) -> Option<Type> {
    self.stack.last().copied()
  }

  pub fn truncate(&mut self, count: usize) {
    let length = self.stack.len().saturating_sub(count);
    self.stack.truncate(length);
  }

  /// A number in little-endian base 128 with at most `bits` significant bits.
  pub fn number(&self, pc: &mut usize, end: usize, bits: u32) -> Option<u64> {
    let mut value = 0u64;
    let mut shift = 0;
    while *pc < end && shift < bits {
      let byte = *self.code.get(*pc)?;
      let part = u64::from(byte & 127);
      if bits - shift < 7 && part >> (bits - shift) != 0 {
        return None;
      }
      value |= part << shift;
      *pc += 1;
      if byte < 128 {
        return Some(value);
      }
      shift += 7;
    }
    None
  }

  pub fn unsigned(&self, pc: &mut usize, end: usize, message: &'static str) -> Check<u32> {
    let value = self.number(pc, end, 32).and_then(|value| u32::try_from(value).ok());
    value.ok_or(message)
  }

  /// The next operand of the instruction.
  pub fn operand(&self, region: &mut Region, message: &'static str) -> Check<u32> {
    self.unsigned(&mut region.pc, region.end, message)
  }

  /// A length that ends before `limit`.
  pub fn size(&self, pc: &mut usize, limit: usize, message: &'static str) -> Check<usize> {
    let size = self.unsigned(pc, limit, message)? as usize;
    if size > limit.saturating_sub(*pc) {
      return Err(message);
    }
    Ok(size)
  }

  /// Each region must balance its own stack and cannot consume outer
  /// operands. Returns the ways it can end.
  pub fn region(&mut self, pc: usize, end: usize, context: Context, expected: Type) -> Check<u8> {
    if context.level > MAX_BLOCKS {
      return Err("Block nesting limit exceeded");
    }
    let saved = self.saved();
    let mut region = Region {
      pc,
      end,
      base: self.stack.len(),
      exits: FALLTHROUGH,
      candidate: None,
      result: context.result,
      level: context.level,
      loops: context.loops,
    };
    while region.pc < region.end {
      self.offset = region.pc;
      if region.exits & FALLTHROUGH == 0 {
        return Err("Unreachable instruction");
      }
      let op = *self.code.get(region.pc).ok_or("Unknown instruction")?;
      region.pc += 1;
      self.instruction(&mut region, op)?;
    }
    self.undo(saved);
    let falls = region.exits & FALLTHROUGH != 0;
    if expected != types::EMPTY {
      if !falls && self.stack.len() == region.base {
        return Ok(region.exits);
      }
      if self.stack.len() != region.base + 1 || self.top() != Some(expected) || !falls {
        return Err("Invalid expression block value");
      }
      self.stack.pop();
    }
    if self.stack.len() == region.base { Ok(region.exits) } else { Err("Unbalanced stack") }
  }

  fn instruction(&mut self, region: &mut Region, op: u8) -> Check {
    match op {
      b'N' | b'i' | b'R' | b'S' | b'T' | b'B' | b'n' => self.constant(region, op),
      b'x' => self.typed_operator(region),
      b'+' | b'-' | b'*' | b'/' | b'%' | b'_' | b'&' | b'|' | b'^' | b'`' | b'{' | b'}' => {
        self.operator(region, types::INTEGER, op)
      }
      b'=' | b'~' | b'<' | b'>' | b'[' | b']' => self.comparison(region, op),
      b'v' | b'y' | b'Y' => self.conversion(region, op),
      b'p' => self.parse(region),
      b'e' | b'$' | b'q' | b'!' => self.value_instruction(region, op),
      b'r' | b'E' | b'W' => self.stream(region, op),
      b'3' | b'4' | b'5' | b'6' | b'7' => self.test_instruction(region, op),
      b'O' => self.text_method(region),
      b'0' => self.native(region),
      b'#' | b'"' => self.new_list(region, op),
      b'@' => self.list_method(region),
      b'(' | b')' | b'\\' | b';' => self.element(region, op),
      b'F' => self.record(region),
      b'w' | b'f' => self.field(region, op),
      b'Z' => self.variant(region),
      b'M' => self.method_reference(region),
      b'z' => self.function_value(region),
      b'k' => self.call_value(region),
      b'C' => self.call(region),
      b'd' => self.arrange(region),
      b'2' | b'D' => self.stack_instruction(region, op),
      b'V' | b't' | b'L' | b's' | b'g' | b'h' => self.variable(region, op),
      b'U' | b'J' | b'K' | b'A' | b'?' => self.exit(region, op),
      b':' | b'X' => self.iteration(region, op),
      b'P' | b'G' | b'H' => self.repetition(region, op),
      b'j' => self.match_variants(region),
      b'.' => self.match_values(region),
      b'I' | b'm' => self.branch(region, op),
      b'u' | b'1' | b'c' => self.unwrap_value(region, op),
      b'b' | b'l' | b'Q' | b',' | b'\'' => self.task(region, op),
      PAYLOAD => self.payload(region),
      b'8' | b'9' => self.expect_block(region, op),
      b'a' | b'o' => self.short_circuit(region),
      _ => Err("Unknown instruction"),
    }
  }
}
