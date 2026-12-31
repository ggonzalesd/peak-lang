//! Unary operators and interpolated strings.

use crate::base::{error, internal};
use crate::state::{Checker, Kind};
use peak_bytecode::number;
use peak_bytecode::program::{Type, types};
use peak_ir::Op;
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Expr, ExprKind, UnaryOperator};

impl<'t> Checker<'t> {
  /// Fails if the type is a type parameter.
  pub(crate) fn reject_parameter(&self, ty: Type, usage: &str, span: Span) -> Result<()> {
    if self.kind(ty) != Some(Kind::Parameter) {
      return Ok(());
    }
    let name = self.definition(ty).name.as_deref().unwrap_or("");
    let limited = self.parameter_bounds(ty).is_some_and(|id| !self.bound_lists[id].is_empty());
    let message = if limited {
      format!("The interfaces of '{name}' do not let this function {usage}")
    } else {
      format!("'{name}' can be any type, so this function cannot {usage}")
    };
    Err(error(span, "C320", message))
  }

  pub(crate) fn format_number(&mut self, ty: Type, span: Span) {
    if (number::is_number(ty) || ty == types::CHAR) && !number::is_printable(ty) {
      self.emit(Op::Format(ty), types::TEXT, span);
    }
  }

  pub(crate) fn interpolation(&mut self, node: &'t Expr) -> Result<Type> {
    let ExprKind::Interpolation(parts) = &node.kind else {
      return Err(internal("not an interpolation"));
    };
    for part in parts {
      let ty = self.expected_expression(part, types::EMPTY)?;
      if self.display_value(ty, part.start)? {
        continue;
      }
      self.reject_parameter(ty, "print it", part.start)?;
      if self.is_named(ty) {
        let name = self.type_text(ty);
        let name = clip(&name, 150);
        return Err(error(part.start, "C293", format!("Implement 'Display' for '{name}' to print it")));
      }
      if ty == types::EMPTY || ty >= types::VOID {
        let message = "Only numbers, bool, char and string values fit in a string";
        return Err(error(part.start, "C293", message));
      }
      self.format_number(ty, part.start);
    }
    self.emit(Op::Concat(parts.len() as u32), types::TEXT, node.start);
    self.origin = 0;
    Ok(types::TEXT)
  }

  pub(crate) fn unary(&mut self, node: &'t Expr) -> Result<Type> {
    let ExprKind::Unary { operator, value } = &node.kind else {
      return Err(internal("not a unary operator"));
    };
    let operator = *operator;
    let ty = self.expression(value)?;
    let choices = match operator {
      UnaryOperator::Negate => self.operator_methods(ty, "Neg")?,
      _ => Vec::new(),
    };
    if let Some(choice) = choices.first() {
      self.literal.constant = false;
      self.escape(self.origin);
      return self.call_method(choice.method.clone(), ty, node.mark);
    }
    self.origin = 0;
    if operator == UnaryOperator::Not {
      if ty != types::BOOLEAN {
        return Err(error(node.mark, "C204", "Operator '!' expects a bool operand"));
      }
      self.literal.constant = false;
      self.emit(Op::Not, ty, node.mark);
      return Ok(ty);
    }
    let bits = operator == UnaryOperator::BitNot;
    let wrong = if bits { number::is_float(ty) } else { number::is_unsigned(ty) };
    if !number::is_number(ty) || wrong {
      let (sign, wanted) = if bits { ('~', "an integer") } else { ('-', "a signed number") };
      return Err(error(node.mark, "C204", format!("Operator '{sign}' expects {wanted} operand")));
    }
    let op = if bits { Op::BitNot } else { Op::Negate };
    self.emit(op, ty, node.mark);
    Ok(ty)
  }
}
