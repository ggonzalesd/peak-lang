//! `or_else` and `ok_or`, whose argument is only evaluated on failure. The other
//! methods of an Option and a Result are in the prelude.

use crate::base::error;
use crate::calls::arguments::only_argument;
use crate::expressions::expression::{ChainKind, require, upcoming};
use crate::notes::Meaning;
use crate::state::{Chain, Checker, Kind};
use crate::statements::blocks::BodyRef;
use crate::suggest::similar_to;
use crate::variables::hidden;
use peak_bytecode::program::{FAILURE_TAG, SUCCESS_TAG, Type, types};
use peak_ir::{Op, VariantCase};
use peak_source::{Result, Span};
use peak_syntax::ast::{Expr, ExprKind, Name};

impl<'t> Checker<'t> {
  /// Types that are not an Option or a Result have no members here.
  pub(crate) fn failure_member(
    &mut self,
    ty: Type,
    node: &'t Expr,
    name: &'t Name,
    chain: &mut Chain<'t>,
  ) -> Result<Type> {
    let option = self.kind(ty) == Some(Kind::Option);
    let or_else = self.is_failure(ty) && &*name.text == "or_else";
    let ok_or = option && &*name.text == "ok_or";
    if !or_else && !ok_or {
      if ty == types::VOID || upcoming(chain, ChainKind::Call).is_none() {
        return Err(error(name.span, "C270", "Expected a struct before the field"));
      }
      let owner = self.type_text(ty);
      let message = match self.unseen_method(self.layout(ty), &name.text) {
        Some(unseen) => unseen,
        None if option && &*name.text == "flatten" => {
          format!("flatten needs an Option inside another, as in Option<Option<int>>. This is '{owner}'")
        }
        None => {
          let own = similar_to(&name.text, ["or_else"]);
          let hint = if own.is_empty() { self.similar_method(self.layout(ty), &name.text) } else { own };
          format!("Unknown method '{}' of '{owner}'{hint}", name.text)
        }
      };
      return Err(error(name.span, "C256", message));
    }
    self.note_failure_method(name, ty);
    let argument = only_argument(require(chain, ChainKind::Call, name.after, '(')?)?;
    let result = match ok_or {
      true => {
        let wanted = self.final_type(chain);
        self.ok_or(ty, argument, wanted, node.mark)?
      }
      false => self.or_else(ty, argument, node.mark)?,
    };
    self.origin = 0;
    Ok(result)
  }

  fn or_else(&mut self, ty: Type, argument: &'t Expr, mark: Span) -> Result<Type> {
    let success = self.payload_type(ty, SUCCESS_TAG as usize);
    if matches!(argument.kind, ExprKind::Lambda(_)) && self.kind(success) != Some(Kind::Function) {
      let message = match self.kind(ty) {
        Some(Kind::Result) => {
          "or_else takes a value, as in or_else(0). To use the error, write 'catch e { ... }'"
        }
        _ => "or_else takes a value, as in or_else(0). It is only calculated when it is needed",
      };
      return Err(error(argument.start, "C209", message));
    }
    let body = BodyRef { statements: &[], value: Some(argument), close: Span::default(), lambda: false };
    self.recover(ty, mark, body, None)
  }

  /// A Result with the value of the Option, or with the argument as its error.
  /// `wanted` is the type that the context gives, if there is one.
  fn ok_or(&mut self, ty: Type, argument: &'t Expr, wanted: Type, mark: Span) -> Result<Type> {
    if matches!(argument.kind, ExprKind::Lambda(_)) {
      let message =
        "ok_or takes the error, as in ok_or(\"missing\"). It is only calculated when it is needed";
      return Err(error(argument.start, "C210", message));
    }
    let wanted = match self.kind(wanted) {
      Some(Kind::Result) => self.payload_type(wanted, FAILURE_TAG as usize),
      _ => types::EMPTY,
    };
    self.escape(self.origin);
    let success = self.payload_type(ty, SUCCESS_TAG as usize);
    let (floor, saved) = (self.move_floor, self.locals.len());
    self.move_floor = saved;
    let slot = self.add_local(hidden(success));
    let (otherwise, result) = self.nested(|checker| {
      let failure = checker.expected_expression(argument, wanted)?;
      if failure == types::VOID || failure == types::EMPTY {
        return Err(error(argument.start, "C210", "ok_or needs a value as the error"));
      }
      checker.escape(checker.origin);
      let result = checker.standard_enum(Kind::Result, success, failure, argument.whole())?;
      Ok(checker.construct(result, FAILURE_TAG, mark))
    })?;
    let (body, _) = self.nested(|checker| {
      checker.read_slot(success, slot, mark);
      Ok(checker.construct(result, SUCCESS_TAG, mark))
    })?;
    let cases = vec![
      VariantCase { tag: SUCCESS_TAG, slot: Some(slot), body },
      VariantCase { tag: FAILURE_TAG, slot: None, body: otherwise },
    ];
    self.emit(Op::Match(cases), result, mark);
    self.locals.truncate(saved);
    self.move_floor = floor;
    Ok(result)
  }

  pub(crate) fn note_failure_method(&self, name: &Name, ty: Type) {
    self.note_given(name, "failure", Meaning::Method, || {
      let value = self.type_text(self.payload_type(ty, SUCCESS_TAG as usize));
      match &*name.text {
        "ok_or" => format!("<E>(error: E) -> {value} ! E"),
        _ => format!("({value}) -> {value}"),
      }
    });
  }
}
