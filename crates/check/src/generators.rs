//! Functions that give several values with `yield`.

use peak_bytecode::program::{FAILURE_TAG, SUCCESS_TAG, Type, types};
use peak_ir::Op;
use peak_source::{Result, Span};
use peak_syntax::ast::{Expr, ExprKind, Transfer};

use crate::base::{error, internal};
use crate::state::{Checker, Exits, Kind};
use crate::statements::bindings::value_span;
use crate::types::lookup::named;
use crate::using::Exit;

impl<'t> Checker<'t> {
  /// The `Option<T>` that a `Generator<T>` gives each time.
  pub(crate) fn generated(&self, generator: Type) -> Type {
    self.payload_type(self.payload_type(generator, 0), 0)
  }

  /// Whether this is a `Generator` or an `AsyncGenerator`, which is true.
  pub(crate) fn generator_kind(&self, ty: Type) -> Option<bool> {
    if self.kind(ty) != Some(Kind::Record) {
      return None;
    }
    let definition = self.definition(self.layout(ty));
    if definition.module != self.prelude() {
      return None;
    }
    let item = self.generics.get(definition.generic?)?.item;
    let is = |names: [&str; 2]| names.iter().any(|name| named(item, name));
    match is(["AsyncGenerator", "AsyncGeneratorOutput"]) {
      true => Some(true),
      false => is(["Generator", "GeneratorOutput"]).then_some(false),
    }
  }

  /// The type of its last value, which comes with `output`.
  pub(crate) fn output_of(&self, generator: Type) -> Option<Type> {
    self.generator_kind(generator)?;
    let task = self.members(generator).get(1)?.payload;
    Some(self.payload_type(task, 0))
  }

  /// `return;`, or `return value;` if it has an output.
  pub(crate) fn finish_generator(&mut self, value: Option<&'t Transfer>, start: Span) -> Result<Exits> {
    let result = self.active().ok_or_else(|| internal("a return without a function"))?.result;
    match (value, self.output_of(result)) {
      (None, None) => {
        if self.has_open() {
          self.close_from(self.closer_floor, Exit::Done, start)?;
        }
      }
      (None, Some(_)) => return Err(error(start, "C218", "Expected a return value")),
      (Some(value), None) => {
        let message = "This generator has no output. Give a value with 'yield', or write the type after '->'";
        return Err(error(value_span(value), "C343", message));
      }
      (Some(value), Some(output)) => {
        let (actual, source) = self.transfer(value, output)?;
        let actual = self.converted_result(actual, output, value_span(value))?;
        if actual != output {
          return Err(self.mismatch(value_span(value), "C218", "Expected", output, actual));
        }
        self.escape(source);
        if self.has_open() {
          self.close_under(output, Exit::Done, start)?;
        }
        self.emit(Op::Output, types::EMPTY, start);
      }
    }
    self.end_generator(start)?;
    Ok(Exits::RETURNS)
  }

  /// Notes a loop that takes its generator from a call, so nobody can ask for
  /// the output.
  pub(crate) fn note_output(&mut self, source: Type, value: &Expr) {
    if matches!(value.kind, ExprKind::Call { .. }) && self.output_of(source).is_some() {
      self.lost_outputs.push(value.start);
    }
  }

  /// `yield value;`
  pub(crate) fn give(&mut self, value: &'t Transfer, start: Span) -> Result<Exits> {
    let Some(function) = self.active().filter(|function| function.generator.is_some()) else {
      return Err(error(start, "C343", "'yield' needs a generator. Write 'gen' before its 'fn'"));
    };
    let (fallible, item) = (function.fallible, self.body_result(function));
    let expected = if fallible { self.payload_type(item, SUCCESS_TAG as usize) } else { item };
    let (actual, source) = self.transfer(value, expected)?;
    if actual != expected {
      let (given, needed) = (self.type_text(actual), self.type_text(expected));
      return Err(error(
        value_span(value),
        "C343",
        format!("This generator gives '{needed}', not '{given}'"),
      ));
    }
    self.escape(source);
    if fallible {
      self.construct(item, SUCCESS_TAG, start);
    }
    self.reject_wait(start)?;
    self.emit(Op::Yield, types::BOOLEAN, start);
    let (otherwise, ()) = self.nested(|checker| {
      checker.close_from(checker.closer_floor, Exit::Cancelled, start)?;
      checker.emit(Op::Leave, types::EMPTY, start);
      Ok(())
    })?;
    self.emit(Op::If { body: Vec::new(), otherwise }, types::EMPTY, start);
    Ok(Exits::FALLS)
  }

  /// Returns what is on the stack. For a generator it is its last value.
  pub(crate) fn emit_return(&mut self, span: Span) -> Result<()> {
    if let Some(option) = self.last_option()? {
      self.construct(option, SUCCESS_TAG, span);
    }
    self.emit(Op::Return, types::EMPTY, span);
    Ok(())
  }

  pub(crate) fn end_generator(&mut self, span: Span) -> Result<()> {
    let option = self.last_option()?.ok_or_else(|| internal("not a generator"))?;
    self.construct(option, FAILURE_TAG, span);
    self.emit(Op::Return, types::EMPTY, span);
    Ok(())
  }

  fn last_option(&self) -> Result<Option<Type>> {
    let function = self.active().ok_or_else(|| internal("a return without a function"))?;
    Ok(function.generator.map(|_| self.generated(function.result)))
  }
}
