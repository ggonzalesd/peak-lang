//! The functions of C.

use std::rc::Rc;

use peak_bytecode::program::{Type, types};
use peak_ir::{ForeignCall, Op};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::Foreign;

use crate::base::{error, internal};
use crate::state::{Checker, Function, Kind, Node};

/// What the system gives to a call.
const MAX_NUMBERS: usize = 12;
const MAX_REALS: usize = 8;

impl<'t> Checker<'t> {
  /// A pointer, a text, a number or a bool. Only the first two can be null.
  fn goes_to_c(&self, ty: Type) -> bool {
    let whole = self.layout(ty);
    let optional = self.kind(whole) == Some(Kind::Option);
    let inner = self.layout(if optional { self.payload_type(whole, 0) } else { whole });
    if inner >= types::FIRST_ENUM {
      return self.definition(inner).is_extern;
    }
    inner == types::TEXT
      || !optional && matches!(inner, types::INTEGER | types::BOOLEAN | types::I8..=types::F64)
  }

  pub(crate) fn is_pointer(&self, ty: Type) -> bool {
    ty >= types::FIRST_ENUM && self.definition(self.layout(ty)).is_extern
  }

  fn is_bytes(&self, ty: Type) -> bool {
    let list = self.layout(ty);
    self.kind(list) == Some(Kind::List) && self.payload_type(list, 0) == types::U8
  }

  fn wrong_for_c(&self, ty: Type, span: Span) -> Result<()> {
    let text = self.type_text(ty);
    let message = format!(
      "'{}' does not go to C. Use numbers, bool, string, a struct of C or u8[], which is never a result",
      clip(&text, 80)
    );
    Err(error(span, "C351", message))
  }

  pub(crate) fn check_foreign(
    &self,
    function: &Function<'t>,
    node: Node<'t>,
    foreign: &Foreign,
  ) -> Result<()> {
    for (parameter, &ty) in node.parameters.iter().zip(&function.parameters) {
      if !self.goes_to_c(ty) && !self.is_bytes(ty) {
        return self.wrong_for_c(ty, parameter.ty.as_ref().map_or(parameter.name.span, |ty| ty.name.span));
      }
    }
    let span = node.result.as_ref().map_or(node.name.span, |result| match result.name.text.is_empty() {
      true => node.name.span,
      false => result.name.span,
    });
    let result = self.body_result(function);
    let count = foreign.outs.iter().filter(|out| **out).count() + usize::from(foreign.returns);
    let results: Vec<Type> = match count {
      0 => Vec::new(),
      1 => vec![result],
      _ => self.members(result).iter().map(|member| member.payload).collect(),
    };
    if let Some(&wrong) = results.iter().find(|ty| !self.goes_to_c(**ty)) {
      return self.wrong_for_c(wrong, span);
    }
    let is_real = |ty: &&Type| matches!(**ty, types::F32 | types::F64);
    let reals = function.parameters.iter().filter(is_real).count();
    if reals > MAX_REALS || foreign.outs.len() - reals > MAX_NUMBERS {
      let message = "A function of C takes at most 12 numbers, texts and pointers, and 8 floats";
      return Err(error(node.name.span, "C351", message));
    }
    Ok(())
  }

  pub(crate) fn foreign_body(&mut self, node: Node<'t>, parameters: &[Type], result: Type) -> Result<()> {
    let foreign = node.foreign.as_ref().ok_or_else(|| internal("a function that is not of C"))?;
    let mut taken = parameters.iter();
    let mut held = 0;
    let places = foreign.outs.iter().enumerate().filter(|(_, out)| !**out);
    for ((place, _), &ty) in places.zip(parameters) {
      let whole = self.layout(ty);
      let optional = self.kind(whole) == Some(Kind::Option);
      let inner = if optional { self.payload_type(whole, 0) } else { whole };
      if self.is_pointer(inner) && !self.definition(self.layout(inner)).is_parallel {
        held |= 1 << place;
      }
    }
    let call = ForeignCall {
      library: foreign.file.clone(),
      symbol: foreign.symbol.clone(),
      parameters: foreign
        .outs
        .iter()
        .map(|&out| if out { None } else { taken.next().map(|&ty| self.layout(ty)) })
        .collect(),
      returns: foreign.returns,
      is_parallel: foreign.is_parallel,
      is_async: node.is_async,
      held,
    };
    self.emit(Op::Foreign(Rc::new(call)), self.layout(result), node.name.span);
    Ok(())
  }
}
