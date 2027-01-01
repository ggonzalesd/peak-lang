//! Values that a signature changes with `From`, as in `body: from Body`.

use peak_bytecode::program::{Type, types};
use peak_source::{Diagnostic, Result, Span, clip};
use peak_syntax::ast::{Expr, ExprKind};

use crate::base::error;
use crate::state::{Checker, GroupId, Literal};

impl<'t> Checker<'t> {
  /// Calls the `from` that takes the value, which is the last one. `actual` if
  /// it already has the type, or if nothing takes it.
  pub(crate) fn convert(&mut self, actual: Type, target: Type, span: Span) -> Result<Type> {
    if actual == target || actual == types::VOID || target == types::EMPTY {
      return Ok(actual);
    }
    let source = self.literal;
    let choices = self.operator_methods(target, "From")?;
    let index = self.choose(&choices, actual, source);
    let Some(choice) = choices.get(index) else { return Ok(actual) };
    let Some(&wanted) = choice.arguments.first() else { return Ok(actual) };
    let value = self.adapt(actual, source, wanted)?;
    self.as_expected(value, wanted, span)?;
    self.escape(self.origin);
    self.literal = Literal::default();
    self.call_method(choice.method.clone(), types::EMPTY, span)
  }

  /// An argument for a parameter with `from`.
  pub(crate) fn converted_argument(&mut self, argument: &'t Expr, target: Type) -> Result<(Type, GroupId)> {
    let value = match &argument.kind {
      ExprKind::Named { value, .. } => value,
      _ => argument,
    };
    let (actual, group) = self.expression_value(value, target)?;
    if actual == target {
      return Ok((actual, group));
    }
    self.escape(group);
    let result = self.convert(actual, target, value.start)?;
    if result != target {
      let what = match &argument.kind {
        ExprKind::Named { name, .. } => format!("'{}'", name.text),
        _ => "This argument".to_owned(),
      };
      return Err(self.not_convertible(&what, "C210", target, argument.whole())?);
    }
    self.literal = Literal::default();
    Ok((result, self.origin))
  }

  /// A `return` or the value of an anonymous function with `-> from`.
  pub(crate) fn converted_result(&mut self, actual: Type, target: Type, end: Span) -> Result<Type> {
    let function = self.active();
    let converts = function
      .is_some_and(|function| function.converts || function.node.is_some_and(|node| node.converts_result));
    // A whole Result is for the one that checks it.
    let whole = function.is_some_and(|function| function.fallible && function.result == actual);
    if !converts || whole || actual == target {
      return Ok(actual);
    }
    let result = self.convert(actual, target, end)?;
    if result != target {
      return Err(self.not_convertible("This value", "C218", target, end)?);
    }
    if let Some(function) = self.active_mut() {
      function.fresh_result = false;
    }
    Ok(result)
  }

  fn not_convertible(
    &mut self,
    what: &str,
    code: &'static str,
    target: Type,
    span: Span,
  ) -> Result<Box<Diagnostic>> {
    let sources: Vec<_> = self
      .operator_methods(target, "From")?
      .iter()
      .filter_map(|choice| choice.arguments.first().map(|&source| self.type_text(source)))
      .collect();
    let text = self.type_text(target);
    let text = clip(&text, 80);
    let message = match &sources[..] {
      [] => format!("{what} needs a '{text}', and nothing else can be one. Write an 'impl From' for it"),
      _ => format!("{what} needs a '{text}', or what can be one: {}", sources.join(", ")),
    };
    Ok(error(span, code, clip(&message, 255)))
  }
}
