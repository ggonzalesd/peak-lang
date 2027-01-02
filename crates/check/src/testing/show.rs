//! The lines that explain a failed assert.

use crate::base::{error, internal};
use crate::lambdas::left_of;
use crate::state::{Checker, Kind};
use peak_bytecode::program::{Type, types};
use peak_bytecode::text::TextOperation;
use peak_ir::{Op, Place, Region, Slot};
use peak_source::{Result, Span};
use peak_syntax::ast::{Expr, ExprKind};

/// Joins the lines that explain a failure.
#[derive(Debug, Default)]
pub(crate) struct Detail {
  /// Texts to join.
  pub count: u32,
  /// Values shown. Only the names of up to eight are kept.
  pub values: usize,
  pub names: [Option<String>; 8],
}

impl<'t> Checker<'t> {
  /// Adds the value that a slot or an expression gives, with quotes around a
  /// string or a char. Adds nothing and returns false if it has no text.
  pub(crate) fn show_value(
    &mut self,
    detail: &mut Detail,
    label: &str,
    ty: Type,
    slot: Slot,
    value: Option<&'t Expr>,
    span: Span,
  ) -> Result<bool> {
    let saved = self.region.len();
    let line = if detail.values > 0 { format!("\n{label}") } else { label.to_owned() };
    self.emit_text(&line, span);
    let quote = self.region.len();
    self.emit_text("", span);
    let ty = match value {
      Some(value) => self.expression(value)?,
      None => {
        let place = Place { slot, variable: None, shared: None };
        self.emit(Op::Get { place, unopened: false }, ty, span);
        ty
      }
    };
    let hidden =
      matches!(self.kind(ty), Some(Kind::Method { .. } | Kind::Function | Kind::Task | Kind::Parameter));
    if ty == types::EMPTY || ty == types::VOID || hidden {
      // Forget the instructions that read it.
      self.region.truncate(saved);
      return Ok(false);
    }
    let mark = match ty {
      types::TEXT => "\"",
      types::CHAR => "'",
      _ => "",
    };
    let placeholder = self.region.get_mut(quote).ok_or_else(|| internal("a lost quote"))?;
    placeholder.op = Op::Text(mark.into());
    if ty > types::VOID {
      self.describe_value(ty, span)?;
    } else {
      self.format_number(ty, span);
    }
    if ty == types::TEXT {
      // Keep the value in one line.
      self.emit_text("\n", span);
      self.emit_text("\\n", span);
      self.emit(Op::TextMethod(TextOperation::Replace as u32), types::TEXT, span);
    }
    self.emit_text(mark, span);
    detail.count += 4;
    detail.values += 1;
    Ok(true)
  }

  pub(crate) fn emit_text(&mut self, text: &str, span: Span) {
    self.emit(Op::Text(text.into()), types::TEXT, span);
  }

  /// The text of a variable or of its fields.
  pub(crate) fn path_text(&self, node: &'t Expr) -> Option<String> {
    match &node.kind {
      ExprKind::Name { name, ty: None } => {
        let known = self.find_local(&name.text).is_some() || self.find_global(&name.text).is_some();
        known.then(|| name.text.to_string())
      }
      ExprKind::Member { left, name, ty: None } => {
        let left = self.path_text(left)?;
        Some(format!("{left}.{}", name.text))
      }
      _ => None,
    }
  }

  /// Reading a variable again has no effects, so a failure can show the ones
  /// in the condition.
  pub(crate) fn show_variables(&mut self, detail: &mut Detail, node: &'t Expr) -> Result<()> {
    if detail.values == detail.names.len() {
      return Ok(());
    }
    if let Some(name) = self.path_text(node) {
      if detail.names.iter().take(detail.values).any(|shown| shown.as_deref() == Some(&*name)) {
        return Ok(());
      }
      let index = detail.values;
      let label = format!("  {name}: ");
      if self.show_value(detail, &label, types::EMPTY, 0, Some(node), node.start)?
        && let Some(shown) = detail.names.get_mut(index)
      {
        *shown = Some(name);
      }
      return Ok(());
    }
    match &node.kind {
      ExprKind::Member { left, .. }
      | ExprKind::Await { left }
      | ExprKind::Unwrap { left }
      | ExprKind::Propagate { left } => self.show_variables(detail, left),
      ExprKind::Index { left, index } => {
        self.show_variables(detail, left)?;
        self.show_variables(detail, index)
      }
      ExprKind::Binary { left, right, .. } => {
        self.show_variables(detail, left)?;
        self.show_variables(detail, right)
      }
      ExprKind::Call { left, arguments } => {
        // A called name is a function or a method, not a value.
        if let ExprKind::Member { left, .. } = &left.kind {
          self.show_variables(detail, left)?;
        }
        self.show_all(detail, arguments)
      }
      ExprKind::Unary { value, .. } | ExprKind::Named { value, .. } | ExprKind::Spread { value } => {
        self.show_variables(detail, value)
      }
      ExprKind::Fill { value, count } => {
        self.show_variables(detail, count)?;
        self.show_variables(detail, value)
      }
      ExprKind::Tuple(values) | ExprKind::List(values) | ExprKind::Interpolation(values) => {
        self.show_all(detail, values)
      }
      _ => Ok(()),
    }
  }

  fn show_all(&mut self, detail: &mut Detail, values: &'t [Expr]) -> Result<()> {
    for value in values {
      self.show_variables(detail, value)?;
    }
    Ok(())
  }

  /// Starts the code for a false condition, which ends in `end_failure`.
  /// Returns the outer region.
  pub(crate) fn begin_failure(&mut self, message: Option<&'t Expr>, span: Span) -> Result<Region> {
    self.emit(Op::Not, types::BOOLEAN, span);
    let outer = self.enter();
    match message {
      None => self.emit_text("", span),
      Some(message) => {
        if self.expected_expression(message, types::EMPTY)? != types::TEXT {
          return Err(error(message.whole(), "C241", "Expected a string message"));
        }
      }
    }
    Ok(outer)
  }

  pub(crate) fn end_failure(&mut self, detail: &Detail, outer: Region, span: Span) {
    if detail.count > 0 {
      self.emit(Op::Concat(detail.count), types::TEXT, span);
    } else {
      self.emit_text("", span);
    }
    self.emit(Op::Assert, types::EMPTY, span);
    let body = self.leave(outer);
    self.emit(Op::If { body, otherwise: Vec::new() }, types::EMPTY, span);
  }

  /// A comparison about the calls of a mock also shows them.
  pub(crate) fn show_calls(&mut self, detail: &mut Detail, node: &'t Expr) -> Result<()> {
    let mut next = Some(node);
    while let Some(node) = next {
      next = left_of(node);
      if let ExprKind::Binary { right, .. } = &node.kind {
        self.show_calls(detail, right)?;
      }
      let ExprKind::Member { left: method, name, .. } = &node.kind else {
        continue;
      };
      if !matches!(&*name.text, "calls" | "results") {
        continue;
      }
      let ExprKind::Member { left: mock, .. } = &method.kind else {
        continue;
      };
      let ExprKind::Name { name: mock, .. } = &mock.kind else {
        continue;
      };
      let Some(path) = self.path_text(node) else {
        continue;
      };
      let ty = match self.find_local(&mock.text) {
        Some(local) => self.locals[local].ty,
        None => {
          let variable = self.find_global(&mock.text);
          let variable = variable.ok_or_else(|| internal("a mock that is not a variable"))?;
          self.variables[variable as usize].ty
        }
      };
      if self.is_mock(ty) {
        let label = format!("  {path}: ");
        self.show_value(detail, &label, types::EMPTY, 0, Some(node), node.start)?;
      }
    }
    Ok(())
  }
}
