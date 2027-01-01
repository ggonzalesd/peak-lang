//! Catch, unwrap and the propagation of errors.

use crate::base::{error, internal};
use crate::functions::lookup::Method;
use crate::matching::pattern::PATTERN_REASON;
use crate::state::{Checker, Exits, Kind};
use crate::statements::blocks::BodyRef;
use crate::types::TASK_CANCELLED;
use crate::using::Exit;
use crate::variables::{fixed_binding, hidden};
use peak_bytecode::program::{FAILURE_TAG, SUCCESS_TAG, Type, types};
use peak_ir::Op;
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Expr, ExprKind, Module, Name};

impl<'t> Checker<'t> {
  /// The body gives the value when `ty` has a failure.
  pub(crate) fn recover(
    &mut self,
    ty: Type,
    mark: Span,
    body: BodyRef<'t>,
    error_name: Option<&'t Name>,
  ) -> Result<Type> {
    let success = self.payload_type(ty, SUCCESS_TAG as usize);
    let failure = self.payload_type(ty, FAILURE_TAG as usize);
    let (floor, saved) = (self.move_floor, self.locals.len());
    self.move_floor = saved;
    let mut slot = None;
    if let Some(name) = error_name {
      if failure == types::EMPTY {
        let message = format!("Unknown variable '{}'", name.text);
        return Err(error(name.span, "C001", message));
      }
      let mut variable = fixed_binding(name, PATTERN_REASON)?;
      variable.ty = failure;
      slot = Some(self.add_local(variable));
    }
    let (region, value) = self.nested(|checker| {
      let mut exits = Exits::NONE;
      checker.body_value(body, success, false, &mut exits)
    })?;
    if value != types::EMPTY && value != success {
      let span = body.value.map_or(body.close, |value| value.whole());
      return Err(self.mismatch(span, "C209", "The value in place of the error has to be", success, value));
    }
    self.emit(Op::Recover { slot, body: region }, success, mark);
    self.locals.truncate(saved);
    self.move_floor = floor;
    Ok(success)
  }

  /// The `from` of `impl From<source> for target`.
  pub(crate) fn find_from(&mut self, source: Type, target: Type) -> Result<Option<Method>> {
    let choices = self.operator_methods(target, "From")?;
    let layout = self.layout(source);
    let mut choices = choices.into_iter();
    let chosen =
      choices.find(|choice| choice.arguments.first().is_some_and(|&taken| self.layout(taken) == layout));
    Ok(chosen.map(|choice| choice.method))
  }

  /// Leaves the function with the error changed by its From, as in
  /// `catch error { fail Target.from(error) }`.
  pub(crate) fn convert_error(&mut self, ty: Type, span: Span) -> Result<()> {
    let function = self.active().ok_or_else(|| internal("a propagation in main code"))?;
    let result = self.body_result(function);
    let source = self.payload_type(ty, FAILURE_TAG as usize);
    let target = self.payload_type(result, FAILURE_TAG as usize);
    let found = if source == target { None } else { self.find_from(source, target)? };
    if found.is_none() && source != target {
      let (to, from) = (self.type_text(target), self.type_text(source));
      let (to, from) = (clip(&to, 90), clip(&from, 90));
      let message = if self.is_named(target) {
        format!("The function fails with '{to}'. '?' needs 'impl From<{from}> for {to}'")
      } else {
        format!("The function fails with '{to}', not '{from}'. Change the error with map_err")
      };
      return Err(error(span, "C240", message));
    };
    self.escape(self.origin);
    let saved = self.locals.len();
    let success = self.payload_type(ty, SUCCESS_TAG as usize);
    let slot = self.add_local(hidden(source));
    let (body, ()) = self.nested(|checker| {
      if checker.has_open() {
        checker.close_from(checker.closer_floor, Exit::Failed, span)?;
      }
      checker.read_slot(source, slot, span);
      if let Some(method) = found {
        checker.call_method(method, types::EMPTY, span)?;
      }
      checker.construct(result, FAILURE_TAG, span);
      checker.emit_return(span)
    })?;
    self.emit(Op::Recover { slot: Some(slot), body }, success, span);
    self.locals.truncate(saved);
    self.origin = 0;
    Ok(())
  }

  /// Stops the program with the error as text. The VM only knows texts, so any
  /// other error becomes a `Result<T, string>` first.
  pub(crate) fn unwrap_result(&mut self, ty: Type, expected: bool, span: Span) -> Result<()> {
    let success = self.payload_type(ty, SUCCESS_TAG as usize);
    let failure = self.layout(self.payload_type(ty, FAILURE_TAG as usize));
    let displayed = failure > types::VOID && !self.operator_methods(failure, "Display")?.is_empty();
    let direct = if failure <= types::VOID {
      failure == types::TEXT
    } else {
      self.kind(failure) == Some(Kind::Parameter)
        || (self.definition(failure).module == Module::Builtin && failure != TASK_CANCELLED)
        || (expected && !displayed && self.is_enum(failure))
    };
    if direct {
      self.emit(Op::Unwrap, success, span);
      return Ok(());
    }
    let saved = self.locals.len();
    let slot = self.add_local(hidden(failure));
    let (body, ()) = self.nested(|checker| {
      if !displayed {
        checker.emit(Op::Text("Expected Ok but found ".into()), types::TEXT, span);
      }
      checker.read_slot(failure, slot, span);
      checker.describe_value(failure, span)?;
      if !displayed {
        checker.emit(Op::Concat(2), types::TEXT, span);
      }
      let text = checker.standard_enum(Kind::Result, success, types::TEXT, span)?;
      checker.construct(text, FAILURE_TAG, span);
      checker.emit(Op::Unwrap, success, span);
      Ok(())
    })?;
    self.emit(Op::Recover { slot: Some(slot), body }, success, span);
    self.locals.truncate(saved);
    Ok(())
  }

  /// `value!` or `value?`.
  pub(crate) fn unwrap_value(&mut self, ty: Type, node: &'t Expr) -> Result<Type> {
    self.unwrap_at(ty, matches!(node.kind, ExprKind::Propagate { .. }), node.mark)
  }

  /// The mark is the operator, which is `?` if it propagates.
  pub(crate) fn unwrap_at(&mut self, ty: Type, propagate: bool, mark: Span) -> Result<Type> {
    // An error that leaves a test makes it fail.
    let propagate = propagate && (self.active.is_some() || !self.testing);
    if !self.is_failure(ty) {
      let operator = if propagate { '?' } else { '!' };
      let message = format!("{} cannot fail. Remove the '{operator}'", self.short_type(ty));
      return Err(error(mark, "C282", message));
    }
    let result = self.active().map(|function| self.body_result(function));
    if propagate && !result.is_some_and(|result| self.kind(result) == self.kind(ty)) {
      return Err(error(mark, "C240", "Incompatible propagation target"));
    }
    let success = self.payload_type(ty, SUCCESS_TAG as usize);
    if propagate && self.active().is_some_and(|function| function.generator.is_some()) {
      if self.kind(ty) != Some(Kind::Result) || !self.active().is_some_and(|function| function.fallible) {
        return Err(error(mark, "C240", "Only an error leaves a generator with '?', and it needs '! E'"));
      }
      self.convert_error(ty, mark)?;
      return Ok(success);
    }
    if propagate && self.has_open() {
      self.leave_failed(ty, mark)?;
      return Ok(success);
    }
    if propagate
      && let Some(result) = result
      && self.payload_type(result, FAILURE_TAG as usize) != self.payload_type(ty, FAILURE_TAG as usize)
    {
      self.convert_error(ty, mark)?;
      return Ok(success);
    }
    if propagate {
      self.emit(Op::Propagate, success, mark);
    } else if self.kind(ty) == Some(Kind::Option) {
      self.emit(Op::UnwrapOption, success, mark);
    } else {
      self.unwrap_result(ty, false, mark)?;
    }
    Ok(success)
  }
}
