//! Return and fail.

use crate::base::{error, internal};
use crate::state::{Build, Checker, Exits};
use crate::statements::bindings::value_span;
use crate::using::Exit;
use peak_bytecode::program::{FAILURE_TAG, SUCCESS_TAG, Type, types};
use peak_ir::Op;
use peak_source::{Result, Span};
use peak_syntax::ast::{Statement, StatementKind, Transfer};

impl<'t> Checker<'t> {
  pub(crate) fn function_exit(&mut self, node: &'t Statement) -> Result<Exits> {
    let (failure, value) = match &node.kind {
      StatementKind::Fail(value) => (true, Some(value)),
      StatementKind::Return(value) => (false, value.as_ref()),
      _ => return Err(internal("not a return")),
    };
    if failure && !self.active().is_some_and(|function| function.fallible) {
      return Err(error(node.start, "C242", "Use fail inside a function declared with '-> T ! E'"));
    }
    let Some(function) = self.active() else {
      return self.main_exit(node, value);
    };
    if function.generator.is_some() && !failure {
      return self.finish_generator(value, node.start);
    }
    let (result, fallible, lambda) =
      (self.body_result(function), function.fallible, function.build == Build::Lambda);
    let tag = if failure { FAILURE_TAG } else { SUCCESS_TAG };
    let mut expected = if fallible { self.payload_type(result, tag as usize) } else { result };
    let inferred = lambda && result == types::EMPTY;
    let open = lambda && !failure && self.is_open(result);
    let mut whole = false;
    if lambda
      && !failure
      && let Some(Transfer::Value(value)) = value
    {
      expected = self.lambda_context(value)?;
    }
    match value {
      None => {
        if inferred {
          self.set_result(types::VOID)?;
          expected = types::VOID;
        }
        if open {
          expected = types::VOID;
          self.close_result(expected, node.start)?;
        }
        if expected != types::VOID {
          return Err(error(node.start, "C218", "Expected a return value"));
        }
        self.emit(Op::Unit, types::VOID, node.start);
      }
      Some(value) => {
        let mut actual = self.returned_value(value, expected)?;
        let end = value_span(value);
        if inferred {
          actual = self.lambda_result(actual, end)?;
          expected = actual;
          self.set_result(actual)?;
        } else if lambda && fallible && !failure {
          if open {
            actual = self.lambda_result(actual, end)?;
            self.close_result(actual, end)?;
          }
          let result = self.current_result()?;
          expected = self.payload_type(result, SUCCESS_TAG as usize);
          whole = actual == result;
          if whole {
            expected = actual;
          }
        }
        if !failure {
          actual = self.converted_result(actual, expected, end)?;
        }
        if actual != expected {
          return Err(self.wrong_return(failure, (expected, actual), end));
        }
      }
    }
    if self.active().is_some_and(|function| function.fallible) && !whole {
      let result = self.current_result()?;
      self.construct(result, tag, node.start);
    }
    if self.has_open() {
      let given = if inferred || lambda { self.current_result()? } else { result };
      let exit = if failure { Exit::Failed } else { Exit::Done };
      self.close_under(given, exit, node.start)?;
    }
    self.emit_return(node.start)?;
    Ok(Exits::RETURNS)
  }

  /// `return 2;` in the main file ends it with that exit status.
  fn main_exit(&mut self, node: &'t Statement, value: Option<&'t Transfer>) -> Result<Exits> {
    if self.active.is_some() || self.testing || node.start.file != 0 {
      return Err(error(node.start, "C217", "Return outside a function"));
    }
    match value {
      None => {
        self.emit(Op::Integer { number: 0, large: None }, types::INTEGER, node.start);
      }
      Some(value) => {
        let (actual, _) = self.transfer(value, types::INTEGER)?;
        if actual != types::INTEGER {
          let message = "The main file returns its exit status, which is an 'int'";
          return Err(error(value_span(value), "C218", message));
        }
      }
    }
    if self.has_open() {
      self.close_under(types::INTEGER, Exit::Done, node.start)?;
    }
    self.emit(Op::Finish, types::EMPTY, node.start);
    Ok(Exits::RETURNS)
  }

  /// Checks the value and records whether the function still gives a record
  /// that nobody else has.
  fn returned_value(&mut self, value: &'t Transfer, expected: Type) -> Result<Type> {
    let (actual, source) = self.transfer(value, expected)?;
    let group = &self.groups[source];
    let (owned, producer) = (group.owned, group.producer);
    let function = self.active_mut().ok_or_else(|| internal("a return without a function"))?;
    if source == 0 || owned {
      function.fresh_result = false;
    } else if let Some(producer) = producer {
      function.fresh_calls.push(producer);
    }
    self.escape(source);
    Ok(actual)
  }

  fn current_result(&self) -> Result<Type> {
    let function = self.active().ok_or_else(|| internal("a return without a function"))?;
    Ok(self.body_result(function))
  }

  fn set_result(&mut self, result: Type) -> Result<()> {
    let function = self.active_mut().ok_or_else(|| internal("a return without a function"))?;
    function.result = result;
    Ok(())
  }

  fn wrong_return(
    &self,
    failure: bool,
    (expected, actual): (Type, Type),
    end: Span,
  ) -> Box<peak_source::Diagnostic> {
    if failure {
      return self.mismatch(end, "C243", "The error of this function is", expected, actual);
    }
    let node = self.active().and_then(|function| function.node);
    if node.is_some_and(|node| node.is_default) {
      return self.mismatch(end, "C218", "The default value has to be", expected, actual);
    }
    self.mismatch(end, "C218", "Expected", expected, actual)
  }
}
