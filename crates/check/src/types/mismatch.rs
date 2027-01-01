//! What an error says when a value has another type.

use peak_bytecode::number;
use peak_bytecode::program::{FAILURE_TAG, SUCCESS_TAG, Type, types};
use peak_source::{Diagnostic, Span, clip};
use peak_syntax::ast::{Expr, ExprKind};

use crate::base::error;
use crate::state::{Checker, Kind};

/// Bytes of each type, so that both of them and the hint fit in a message.
const TYPE_BYTES: usize = 70;

impl Checker<'_> {
  /// `'Option<int>'`, short enough for a message with two of them.
  pub(crate) fn short_type(&self, ty: Type) -> String {
    clip(&self.type_text(ty), TYPE_BYTES).to_owned()
  }

  /// `string, found int`, and what to write if it is known.
  pub(crate) fn instead(&self, wanted: Type, found: Type) -> String {
    let (expected, given) = (self.short_type(wanted), self.short_type(found));
    if expected == given && !self.is_named(wanted) {
      return format!("{expected}, found one with other parts");
    }
    if expected == given {
      return format!("{expected}, found another type with the same name");
    }
    format!("{expected}, found {given}{}", self.conversion_hint(wanted, found))
  }

  /// `start` goes before the type, as in `Expected`.
  pub(crate) fn mismatch(
    &self,
    span: Span,
    code: &'static str,
    start: &str,
    wanted: Type,
    found: Type,
  ) -> Box<Diagnostic> {
    error(span, code, format!("{start} {}", self.instead(wanted, found)))
  }

  /// `name` is the parameter, if somebody knows it.
  pub(crate) fn wrong_argument(
    &self,
    argument: &Expr,
    (position, name): (usize, Option<&str>),
    function: &str,
    (wanted, found): (Type, Type),
  ) -> Box<Diagnostic> {
    let name = match &argument.kind {
      ExprKind::Named { name, .. } => Some(&*name.text),
      _ => name,
    };
    let which = match name {
      Some(name) => format!("'{}'", clip(name, 40)),
      None => position.to_string(),
    };
    let start = match function {
      "" => format!("Argument {which} has to be"),
      _ => format!("Argument {which} of '{}' has to be", clip(function, 40)),
    };
    self.mismatch(argument.whole(), "C210", &start, wanted, found)
  }

  pub(crate) fn wrong_field(&self, span: Span, field: &str, wanted: Type, found: Type) -> Box<Diagnostic> {
    self.mismatch(span, "C253", &format!("Field '{}' is", clip(field, 60)), wanted, found)
  }

  fn conversion_hint(&self, wanted: Type, found: Type) -> String {
    let inside = |ty, tag: u32| self.payload_type(ty, tag as usize);
    let same = |a, b| self.layout(a) == self.layout(b);
    match self.kind(found) {
      Some(Kind::Option) if same(inside(found, SUCCESS_TAG), wanted) => {
        return ". Take its value with '?', '!' or or_else".to_owned();
      }
      Some(Kind::Result) if same(inside(found, SUCCESS_TAG), wanted) => {
        return ". Handle its error with '?', '!' or catch".to_owned();
      }
      Some(Kind::Task) if same(self.payload_type(found, 0), wanted) => {
        return ". Wait for it with '.await'".to_owned();
      }
      _ => {}
    }
    match self.kind(wanted) {
      Some(Kind::Option) if same(inside(wanted, SUCCESS_TAG), found) => {
        return ". Write Some(...)".to_owned();
      }
      Some(Kind::Result) if same(inside(wanted, SUCCESS_TAG), found) => {
        return ". Write Ok(...)".to_owned();
      }
      Some(Kind::Result) if same(inside(wanted, FAILURE_TAG), found) => {
        return ". Write Err(...)".to_owned();
      }
      _ => {}
    }
    if number::is_number(wanted) && number::is_number(found) {
      return format!(". Convert it with {}(...)", self.type_text(wanted));
    }
    if wanted == types::TEXT && (number::is_number(found) || matches!(found, types::CHAR | types::BOOLEAN)) {
      return ". Put it in a text, as in \"{value}\"".to_owned();
    }
    String::new()
  }
}
