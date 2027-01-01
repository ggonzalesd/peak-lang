//! Anonymous functions whose context knows the error and not the value, as in
//! the `fn(int) -> Task<R ! E>` of a generic function. Until the first value,
//! their result is a `Result` with `EMPTY` for the value.

use peak_bytecode::program::{FAILURE_TAG, SUCCESS_TAG, Type, types};
use peak_ir::Region;
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Expr, ExprKind};

use crate::base::{error, internal};
use crate::generics::infer::Inference;
use crate::state::{Checker, Kind};

fn replace(region: &mut Region, from: Type, to: Type) {
  for instruction in region {
    if instruction.ty == from {
      instruction.ty = to;
    }
    for inner in instruction.op.regions_mut() {
      replace(inner, from, to);
    }
  }
}

impl<'t> Checker<'t> {
  pub(crate) fn is_open(&self, result: Type) -> bool {
    self.kind(result) == Some(Kind::Result) && self.payload_type(result, SUCCESS_TAG as usize) == types::EMPTY
  }

  /// The result that `value` has to give, or `EMPTY` if the error is not known.
  pub(crate) fn open_result(
    &mut self,
    inference: &Inference,
    value: &'t Expr,
    pattern: Type,
  ) -> Result<Type> {
    let ExprKind::Lambda(source) = &value.kind else { return Ok(types::EMPTY) };
    let inner = match source.is_async {
      true if self.kind(pattern) == Some(Kind::Task) => self.payload_type(pattern, 0),
      true => return Ok(types::EMPTY),
      false => pattern,
    };
    if self.kind(inner) != Some(Kind::Result) {
      return Ok(types::EMPTY);
    }
    let failure = self.payload_type(inner, FAILURE_TAG as usize);
    let failure = self.substitute(inference, failure, value.start)?;
    if failure == types::EMPTY {
      return Ok(types::EMPTY);
    }
    let result = self.standard_enum(Kind::Result, types::EMPTY, failure, value.start)?;
    Ok(if source.is_async { self.task_type(result) } else { result })
  }

  /// The result of the current function after its first value. A value that is
  /// already a Result is the whole one.
  pub(crate) fn close_result(&mut self, value: Type, span: Span) -> Result<Type> {
    let open = self.active().ok_or_else(|| internal("a result without a function"))?.result;
    let failure = self.payload_type(open, FAILURE_TAG as usize);
    let result = match self.kind(value) {
      Some(Kind::Result) => value,
      _ => self.standard_enum(Kind::Result, value, failure, span)?,
    };
    let found = self.payload_type(result, FAILURE_TAG as usize);
    if found != failure {
      let (wanted, found) = (self.type_text(failure), self.type_text(found));
      let (wanted, found) = (clip(&wanted, 90), clip(&found, 90));
      let message = format!("This function fails with '{wanted}', not '{found}'. Change it with '?'");
      return Err(error(span, "C218", message));
    }
    let function = self.active_mut().ok_or_else(|| internal("a result without a function"))?;
    function.result = result;
    Ok(result)
  }

  /// The errors before the first value were built without knowing its type.
  pub(crate) fn finish_open(&self, body: &mut Region, open: Type, result: Type) {
    if self.is_open(open) && open != result {
      replace(body, open, result);
    }
  }
}
