//! Divisions by a zero that the source already shows, as in `1 / 0`. They go
//! last, because a literal can still become a float, which has an infinity.

use std::collections::HashSet;

use crate::base::error;
use crate::state::Checker;
use peak_bytecode::number::{self, Number, operate};
use peak_bytecode::program::Type;
use peak_ir::{Arithmetic, Instruction, Op};
use peak_source::Span;

impl Checker<'_> {
  pub(crate) fn check_divisions(&mut self, main: &[Instruction]) {
    let mut found = Vec::new();
    find(main, &mut found);
    for function in &self.functions {
      find(&function.body, &mut found);
    }
    // A generic function has a body for each of its types.
    let mut seen = HashSet::new();
    found.retain(|span| seen.insert((span.file, span.offset)));
    for span in found {
      self.report(*error(span, "C350", "Division by zero. It always stops the program"));
    }
  }
}

fn find(region: &[Instruction], found: &mut Vec<Span>) {
  // The last values on the stack that only depend on literals.
  let mut known: Vec<(Number, Span)> = Vec::new();
  for instruction in region {
    instruction.op.regions().into_iter().for_each(|inner| find(inner, found));
    let value = match &instruction.op {
      Op::Integer { number, .. } => Some((Number(*number), instruction.span)),
      Op::Negate if number::is_integer(instruction.ty) => {
        known.pop().and_then(|(value, _)| fold(instruction, b'_', value, Number(0)))
      }
      Op::Arithmetic(operator) if number::is_integer(instruction.ty) => {
        let (right, left) = (known.pop(), known.pop());
        if let Some((Number(0), span)) = right
          && matches!(operator, Arithmetic::Divide | Arithmetic::Remainder)
        {
          found.push(span);
        }
        match (left, right, symbol(*operator)) {
          (Some((left, _)), Some((right, _)), Some(symbol)) => fold(instruction, symbol, left, right),
          _ => None,
        }
      }
      _ => None,
    };
    match value {
      Some(value) => known.push(value),
      None => known.clear(),
    }
  }
}

fn fold(instruction: &Instruction, symbol: u8, left: Number, right: Number) -> Option<(Number, Span)> {
  let ty: Type = instruction.ty;
  operate(ty, symbol, left, right).ok().map(|value| (value, instruction.span))
}

fn symbol(operator: Arithmetic) -> Option<u8> {
  Some(match operator {
    Arithmetic::Add => b'+',
    Arithmetic::Subtract => b'-',
    Arithmetic::Multiply => b'*',
    Arithmetic::Divide => b'/',
    Arithmetic::Remainder => b'%',
    _ => return None,
  })
}
