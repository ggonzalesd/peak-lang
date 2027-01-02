//! Calls of functions of C.

use std::ffi::CString;

use peak_bytecode::program::{Type, types};
use peak_bytecode::verify::{Foreign, Shape};
use peak_sys::library::{Argument, Function, Kind, copy_text};

use crate::heap::{Heap, Object};
use crate::machine::{Failure, Machine, Run, fail, internal};
use crate::value::Value;

const OVERLOAD: &str = "A function of C takes at most 12 numbers, texts and pointers, and 8 floats";

#[derive(Debug)]
pub(crate) struct ForeignCode {
  function: Function,
  call: Foreign,
}

impl ForeignCode {
  pub fn find(call: &Foreign) -> Result<Self, String> {
    match Function::find(&call.library, &call.symbol) {
      Ok(function) => Ok(Self { function, call: call.clone() }),
      Err(reason) => Err(format!("Cannot use '{}' of '{}': {reason}", call.symbol, call.library)),
    }
  }

  fn null(&self, kind: &str) -> Failure {
    let (name, library) = (&self.call.symbol, &self.call.library);
    fail(&format!("'{name}' of '{library}' gave a null {kind}. Declare it with Option"))
  }
}

/// What C says in the low bits of a register.
fn number(raw: u64, ty: Type) -> i64 {
  match ty {
    types::I8 => (raw as i8).into(),
    types::I16 => (raw as i16).into(),
    types::I32 => (raw as i32).into(),
    types::U8 => (raw as u8).into(),
    types::U16 => (raw as u16).into(),
    types::U32 => (raw as u32).into(),
    // The machine keeps every float with 64 bits.
    types::F32 => f64::from(f32::from_bits(raw as u32)).to_bits().cast_signed(),
    _ => raw.cast_signed(),
  }
}

impl Machine<'_> {
  /// The arguments stay on the stack until the function ends.
  pub(crate) fn call_foreign(&mut self, index: u32) -> Run {
    let code = self.code;
    let foreign = code.foreigns.get(index as usize).ok_or_else(|| internal("unknown function of C"))?;
    let call = &foreign.call;
    let taken = call.parameters.iter().flatten().count();
    let from = self.top_start(taken)?;
    let mut buffers = self.buffers(call, from)?;
    // What C gives can be inside one of them.
    let texts = self.texts(call, from)?;
    let mut outs = vec![0_u64; call.parameters.len() - taken];
    let result = {
      let (mut buffers, mut texts, mut outs) = (buffers.iter_mut(), texts.iter(), outs.iter_mut());
      let mut arguments = Vec::with_capacity(call.parameters.len());
      let mut position = from;
      for parameter in &call.parameters {
        let argument = match parameter {
          None => outs.next().map(Argument::Out),
          Some(Shape::Bytes) => buffers.next().map(|(_, bytes)| Argument::Bytes(bytes)),
          Some(Shape::Text { .. }) => {
            texts.next().map(|text| text.as_deref().map_or(Argument::Number(0), Argument::Text))
          }
          Some(shape) => Some(self.argument(*shape, position)?),
        };
        position += usize::from(parameter.is_some());
        arguments.push(argument.ok_or_else(|| internal("a function of C without an argument"))?);
      }
      let real = matches!(call.results.first(), Some(Shape::Number(types::F32 | types::F64))) && call.returns;
      foreign.function.call(&mut arguments, if real { Kind::Real } else { Kind::Number })
    };
    let result = result.ok_or_else(|| fail(OVERLOAD))?;
    for (list, bytes) in &buffers {
      self.take_bytes(*list, bytes)?;
    }
    let raw = call.returns.then_some(result).into_iter().chain(outs);
    for (&shape, raw) in call.results.iter().zip(raw) {
      let value = self.value_of_c(foreign, shape, raw)?;
      self.push(value);
    }
    self.join_results(taken, call.results.len())
  }

  /// The results are above the arguments. Several ones make a tuple.
  fn join_results(&mut self, taken: usize, count: usize) -> Run {
    let from = self.top_start(count)?;
    let value = match self.task.stack.get(from..) {
      Some([]) => Value::default(),
      Some([only]) => *only,
      fields => {
        let fields = fields.unwrap_or_default().to_vec().into_boxed_slice();
        Value::record(self.allocate(Object::Record(fields), Heap::record_cost(count))?)
      }
    };
    self.task.stack.truncate(from.saturating_sub(taken));
    self.push(value);
    Ok(())
  }

  fn texts(&self, call: &Foreign, from: usize) -> Run<Vec<Option<CString>>> {
    let mut texts = Vec::new();
    for (shape, value) in call.parameters.iter().flatten().zip(self.task.stack.iter().skip(from)) {
      let Shape::Text { optional } = *shape else { continue };
      let (tag, inner) = if optional { value.unwrapped() } else { (0, *value) };
      if tag != 0 {
        texts.push(None);
        continue;
      }
      let text = CString::new(self.text(&inner)?);
      texts.push(Some(text.map_err(|_| fail("A text for C cannot have a zero byte"))?));
    }
    Ok(texts)
  }

  fn buffers(&self, call: &Foreign, from: usize) -> Run<Vec<(u32, Vec<u8>)>> {
    let values = self.task.stack.iter().skip(from);
    let lists = call.parameters.iter().flatten().zip(values).filter(|(shape, _)| **shape == Shape::Bytes);
    lists
      .map(|(_, list)| {
        let items = &self.list(list.object)?.items;
        Ok((list.object, items.iter().map(|item| item.bits as u8).collect()))
      })
      .collect()
  }

  /// A list that C only reads can be one that never changes, so nobody writes
  /// what is the same.
  fn take_bytes(&mut self, list: u32, bytes: &[u8]) -> Run {
    let same = |items: &[Value]| items.iter().map(|item| item.bits as u8).eq(bytes.iter().copied());
    if same(&self.list(list)?.items) {
      return Ok(());
    }
    let found = self.heap.list_mut(list).ok_or_else(|| fail("A function of C wrote in a readonly list"))?;
    for (item, &byte) in found.items.iter_mut().zip(bytes) {
      *item = Value::number(byte.into());
    }
    Ok(())
  }

  fn argument(&mut self, shape: Shape, position: usize) -> Run<Argument<'static>> {
    let value = *self.task.stack.get(position).ok_or_else(|| internal("a missing argument"))?;
    let (tag, inner) = value.unwrapped();
    Ok(match shape {
      Shape::Pointer { optional: true } if tag != 0 => Argument::Number(0),
      Shape::Pointer { optional } => {
        self.push(if optional { inner } else { value });
        self.get_field(0)?;
        Argument::Number(self.pop()?.bits.cast_unsigned())
      }
      Shape::Number(types::F64) => Argument::Double(f64::from_bits(value.bits.cast_unsigned())),
      Shape::Number(types::F32) => Argument::Single(f64::from_bits(value.bits.cast_unsigned()) as f32),
      Shape::Number(_) | Shape::Bool => Argument::Number(value.bits.cast_unsigned()),
      Shape::Bytes | Shape::Text { .. } => return Err(internal("a value without its copy")),
    })
  }

  fn value_of_c(&mut self, foreign: &ForeignCode, shape: Shape, raw: u64) -> Run<Value> {
    let (optional, value) = match shape {
      Shape::Number(ty) => return Ok(Value::number(number(raw, ty))),
      Shape::Bool => return Ok(Value::boolean(raw as u8 != 0)),
      Shape::Bytes => return Err(internal("bytes as a result")),
      Shape::Text { optional } => match copy_text(raw) {
        None if optional => return Ok(Value::none()),
        None => return Err(foreign.null("text")),
        Some(text) if std::str::from_utf8(&text).is_err() => {
          let message = format!("The text that '{}' gave is not UTF-8", foreign.call.symbol);
          return Err(fail(&message));
        }
        Some(text) => (optional, self.new_text(text)?),
      },
      Shape::Pointer { optional } => match raw {
        0 if optional => return Ok(Value::none()),
        0 => return Err(foreign.null("pointer")),
        _ => {
          let fields = Box::new([Value::number(raw.cast_signed())]);
          (optional, Value::record(self.allocate(Object::Record(fields), Heap::record_cost(1))?))
        }
      },
    };
    Ok(if optional { value.wrapped(0) } else { value })
  }
}
