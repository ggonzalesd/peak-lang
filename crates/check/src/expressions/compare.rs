//! Comparisons of values that the VM cannot compare on its own.

use crate::base::{error, internal};
use crate::expressions::binary::comparison_operator;
use crate::state::{Checker, Compared, Kind};
use peak_bytecode::program::{Type, types};
use peak_ir::{Comparison, Op};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{BinaryOperator, Expr};

impl<'t> Checker<'t> {
  pub(crate) fn compare(
    &mut self,
    left: Type,
    operator: BinaryOperator,
    right: &'t Expr,
    mark: Span,
  ) -> Result<Type> {
    let comparison = comparison_operator(operator).ok_or_else(|| internal("not a comparison"))?;
    let group = self.origin;
    let outer = self.expected;
    self.expected = self.layout(left);
    let right_type = self.expression(right)?;
    self.expected = outer;
    let other = self.origin;
    let values = self.region.len();
    let equality = matches!(comparison, Comparison::Equal | Comparison::Different);
    // A readonly value is compared as such, and so is the one beside it.
    let readonly = self.is_readonly(left) || self.is_readonly(right_type);
    let left = if readonly && !self.is_abstract(left) { self.readonly_type(left, mark)? } else { left };
    let choices = self.operator_methods(left, if equality { "Equal" } else { "Ordered" })?;
    if choices.is_empty() {
      self.reject_parameter(left, "operate with it", mark)?;
      self.reject_parameter(right_type, "operate with it", mark)?;
    }
    if !self.same_value_type(left, right_type, mark)? {
      return Err(self.cannot_compare(left, right_type, mark));
    }
    self.custom_equal = false;
    let invalid = if equality { !self.is_comparable(left)? } else { choices.is_empty() };
    if invalid {
      return Err(self.not_comparable(left, operator, equality, mark));
    }
    if self.custom_equal || !equality {
      self.escape(group);
      self.escape(other);
    }
    if let Some(choice) = choices.first() {
      let layout = self.layout(right_type);
      if !readonly {
        self.as_expected(right_type, layout, right.whole())?;
      }
      self.call_method(choice.method.clone(), left, mark)?;
    } else {
      self.equal_values(left, mark)?;
    }
    if comparison == Comparison::Different {
      self.emit(Op::Not, types::BOOLEAN, mark);
    }
    if !equality {
      self.emit(Op::Integer { number: 0, large: None }, types::INTEGER, mark);
      self.emit(Op::Compare { operator: comparison, operand: types::INTEGER }, types::BOOLEAN, mark);
    }
    self.compared = Some(Compared { ty: self.layout(left), values });
    self.origin = 0;
    Ok(types::BOOLEAN)
  }

  fn not_comparable(
    &self,
    left: Type,
    operator: BinaryOperator,
    equality: bool,
    mark: Span,
  ) -> Box<peak_source::Diagnostic> {
    if self.is_named(left) && !equality {
      let name = self.type_text(left);
      let name = clip(&name, 150);
      let text = match operator {
        BinaryOperator::Less => "<",
        BinaryOperator::LessEqual => "<=",
        BinaryOperator::Greater => ">",
        _ => ">=",
      };
      return error(mark, "C211", format!("Implement 'Ordered' for '{name}' to use '{text}'"));
    }
    if self.kind(left) == Some(Kind::Function) {
      return error(mark, "C211", "Functions cannot be compared");
    }
    self.cannot_compare(left, left, mark)
  }

  pub(crate) fn cannot_compare(&self, left: Type, right: Type, mark: Span) -> Box<peak_source::Diagnostic> {
    let (first, second) = (self.short_type(left), self.short_type(right));
    let message = match left == right {
      true => format!("Cannot compare two values of type {first} this way"),
      false => format!("Cannot compare {first} with {second}"),
    };
    error(mark, "C211", message)
  }
}
