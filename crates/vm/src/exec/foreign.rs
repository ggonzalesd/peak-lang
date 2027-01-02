//! Calls of functions of C.

use std::ffi::CString;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use peak_bytecode::program::{Type, types};
use peak_bytecode::verify::{Foreign, Shape};
use peak_sys::library::{Argument, Function, Kind, copy_text};

use crate::heap::{Heap, Object};
use crate::machine::{Failure, Machine, Run, Task, fail, internal};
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

/// An argument with its own memory, so any thread can use it.
enum Given {
  Number(u64),
  Double(f64),
  Single(f32),
  Text(CString),
  Bytes { list: u32, bytes: Vec<u8> },
  Out(u64),
}

/// What C gives. A text is a copy, because the next call can change it.
enum Left {
  Raw(u64),
  Text(Option<Vec<u8>>),
}

struct Call {
  function: Function,
  given: Vec<Given>,
  /// `None` until the call ends, or if it takes too many values.
  left: Option<Vec<Left>>,
}

impl Call {
  fn run(&mut self, shape: &Foreign) {
    let real = shape.returns && matches!(shape.results.first(), Some(Shape::Number(types::F32 | types::F64)));
    let arguments = self.given.iter_mut().map(|given| match given {
      Given::Number(value) => Argument::Number(*value),
      Given::Double(value) => Argument::Double(*value),
      Given::Single(value) => Argument::Single(*value),
      Given::Text(text) => Argument::Text(text),
      Given::Bytes { bytes, .. } => Argument::Bytes(bytes),
      Given::Out(value) => Argument::Out(value),
    });
    let mut arguments: Vec<_> = arguments.collect();
    let result = self.function.call(&mut arguments, if real { Kind::Real } else { Kind::Number });
    drop(arguments);
    let Some(result) = result else { return };
    let outs = self.given.iter().filter_map(|given| match given {
      Given::Out(value) => Some(*value),
      _ => None,
    });
    let raw = shape.returns.then_some(result).into_iter().chain(outs);
    // The arguments are still here, and a text of C can be inside one of them.
    let left = shape.results.iter().zip(raw).map(|(shape, raw)| match shape {
      Shape::Text { .. } => Left::Text(copy_text(raw)),
      _ => Left::Raw(raw),
    });
    self.left = Some(left.collect());
  }
}

/// A call in another thread.
pub(crate) struct Working {
  index: u32,
  call: Arc<Mutex<Call>>,
  /// What the program had in each list, which it can change in the meantime.
  before: Vec<Vec<u8>>,
}

/// A pointer that a call in another thread has until it ends.
pub(super) struct Busy {
  address: u64,
  index: u32,
  working: Weak<()>,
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

/// The pointers that only one call can use.
fn held<'c>(call: &Foreign, given: &'c [Given]) -> impl Iterator<Item = u64> + use<'c> {
  let bits = call.held;
  given.iter().enumerate().filter_map(move |(place, given)| match given {
    Given::Number(address)
      if *address != 0 && bits.checked_shr(place as u32).is_some_and(|bit| bit & 1 != 0) =>
    {
      Some(*address)
    }
    _ => None,
  })
}

impl<'a> Machine<'a> {
  /// The arguments stay on the stack until the function ends.
  pub(crate) fn call_foreign(&mut self, index: u32) -> Run {
    let foreign = self.foreign(index)?;
    if foreign.call.waits && self.must_leave() {
      return self.leave();
    }
    let given = self.given(&foreign.call)?;
    if foreign.call.held != 0 {
      self.reject_busy(foreign, &given)?;
    }
    let mut call = Call { function: foreign.function, given, left: None };
    if foreign.call.waits {
      return self.send_call(foreign, index, call);
    }
    call.run(&foreign.call);
    self.finish_call(foreign, call, None)
  }

  fn foreign(&self, index: u32) -> Run<&'a ForeignCode> {
    let code = self.code;
    code.foreigns.get(index as usize).ok_or_else(|| internal("unknown function of C"))
  }

  fn send_call(&mut self, foreign: &ForeignCode, index: u32, call: Call) -> Run {
    let working = Arc::new(());
    for address in held(&foreign.call, &call.given) {
      self.tasks.busy.push(Busy { address, index, working: Arc::downgrade(&working) });
    }
    let before = call.given.iter().filter_map(|given| match given {
      Given::Bytes { bytes, .. } => Some(bytes.clone()),
      _ => None,
    });
    let before = before.collect();
    let call = Arc::new(Mutex::new(call));
    self.task.foreign = Some(Box::new(Working { index, call: Arc::clone(&call), before }));
    // What a task that left asked for does not go before this.
    self.tasks.drop_left_jobs();
    let shape = foreign.call.clone();
    let line = (!shape.parallel).then(|| shape.library.clone());
    let number = self.tasks.host.work(line.as_deref(), move || {
      call.lock().unwrap_or_else(PoisonError::into_inner).run(&shape);
      drop((call, working));
    });
    let id = self.park(Task::default())?;
    self.tasks.jobs.insert(number, id);
    self.next_task()
  }

  /// The task runs again after its call.
  pub(crate) fn end_foreign(&mut self) -> Run {
    let working = self.task.foreign.take().ok_or_else(|| internal("no call of C"))?;
    self.pop()?;
    let foreign = self.foreign(working.index)?;
    let call = Arc::into_inner(working.call).ok_or_else(|| fail("No thread can call a function of C"))?;
    let call = call.into_inner().unwrap_or_else(PoisonError::into_inner);
    self.finish_call(foreign, call, Some(&working.before))
  }

  fn finish_call(&mut self, foreign: &ForeignCode, call: Call, before: Option<&[Vec<u8>]>) -> Run {
    let taken = call.given.iter().filter(|given| !matches!(given, Given::Out(_))).count();
    let lost = if before.is_some() { "No thread can call this function of C" } else { OVERLOAD };
    let left = call.left.ok_or_else(|| fail(lost))?;
    let mut place = 0;
    for given in &call.given {
      let Given::Bytes { list, bytes } = given else { continue };
      if before.and_then(|before| before.get(place)) != Some(bytes) {
        self.take_bytes(*list, bytes)?;
      }
      place += 1;
    }
    let count = left.len();
    for (&shape, left) in foreign.call.results.iter().zip(left) {
      let value = self.value_of_c(foreign, shape, left)?;
      self.push(value);
    }
    self.join_results(taken, count)
  }

  /// A pointer that is not `parallel` cannot be in two calls at once.
  fn reject_busy(&mut self, foreign: &ForeignCode, given: &[Given]) -> Run {
    if self.tasks.busy.is_empty() {
      return Ok(());
    }
    self.tasks.busy.retain(|busy| busy.working.strong_count() > 0);
    let mut addresses = held(&foreign.call, given);
    let busy = &self.tasks.busy;
    let Some(found) = addresses.find_map(|address| busy.iter().find(|busy| busy.address == address)) else {
      return Ok(());
    };
    let (name, other) = (&foreign.call.symbol, &self.foreign(found.index)?.call.symbol);
    Err(fail(&format!("'{name}' cannot use a pointer while '{other}' works with it. Await that call first")))
  }

  fn given(&mut self, call: &Foreign) -> Run<Vec<Given>> {
    let mut position = self.top_start(call.parameters.iter().flatten().count())?;
    let mut given = Vec::with_capacity(call.parameters.len());
    for parameter in &call.parameters {
      given.push(match parameter {
        None => Given::Out(0),
        Some(shape) => {
          position += 1;
          self.argument(*shape, position - 1)?
        }
      });
    }
    Ok(given)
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

  fn argument(&mut self, shape: Shape, position: usize) -> Run<Given> {
    let value = *self.task.stack.get(position).ok_or_else(|| internal("a missing argument"))?;
    let (Shape::Text { optional } | Shape::Pointer { optional }) = shape else {
      return Ok(match shape {
        Shape::Number(types::F64) => Given::Double(f64::from_bits(value.bits.cast_unsigned())),
        Shape::Number(types::F32) => Given::Single(f64::from_bits(value.bits.cast_unsigned()) as f32),
        Shape::Bytes => {
          let items = &self.list(value.object)?.items;
          Given::Bytes { list: value.object, bytes: items.iter().map(|item| item.bits as u8).collect() }
        }
        _ => Given::Number(value.bits.cast_unsigned()),
      });
    };
    let (tag, inner) = if optional { value.unwrapped() } else { (0, value) };
    if tag != 0 {
      return Ok(Given::Number(0));
    }
    if matches!(shape, Shape::Text { .. }) {
      let text = CString::new(self.text(&inner)?);
      return text.map(Given::Text).map_err(|_| fail("A text for C cannot have a zero byte"));
    }
    self.push(inner);
    self.get_field(0)?;
    Ok(Given::Number(self.pop()?.bits.cast_unsigned()))
  }

  fn value_of_c(&mut self, foreign: &ForeignCode, shape: Shape, left: Left) -> Run<Value> {
    let raw = match left {
      Left::Raw(raw) => raw,
      Left::Text(text) => return self.text_of_c(foreign, shape, text),
    };
    let (optional, value) = match shape {
      Shape::Number(ty) => return Ok(Value::number(number(raw, ty))),
      Shape::Bool => return Ok(Value::boolean(raw as u8 != 0)),
      Shape::Bytes | Shape::Text { .. } => return Err(internal("not a result of C")),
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

  fn text_of_c(&mut self, foreign: &ForeignCode, shape: Shape, text: Option<Vec<u8>>) -> Run<Value> {
    let optional = shape == Shape::Text { optional: true };
    let Some(text) = text else {
      return if optional { Ok(Value::none()) } else { Err(foreign.null("text")) };
    };
    if std::str::from_utf8(&text).is_err() {
      return Err(fail(&format!("The text that '{}' gave is not UTF-8", foreign.call.symbol)));
    }
    let value = self.new_text(text)?;
    Ok(if optional { value.wrapped(0) } else { value })
  }
}
