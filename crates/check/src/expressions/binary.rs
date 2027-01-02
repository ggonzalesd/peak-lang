//! Binary and logical operators.

use crate::base::{error, internal};
use crate::expressions::names::contains_all;
use crate::state::{Checker, Literal};
use peak_bytecode::number;
use peak_bytecode::program::{Type, types};
use peak_ir::{Arithmetic, Comparison, Instruction, Op};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{BinaryOperator, Expr};

impl<'t> Checker<'t> {
  pub(crate) fn arithmetic(
    &mut self,
    left: Type,
    right: Type,
    operator: BinaryOperator,
    span: Span,
  ) -> Result<Type> {
    if operator == BinaryOperator::Add && left == types::TEXT && right == types::TEXT {
      self.emit(Op::Concat(2), types::TEXT, span);
      return Ok(types::TEXT);
    }
    let text = operator_text(operator);
    require_same_number(left, right, text, span)?;
    let operation = arithmetic_operator(operator).ok_or_else(|| internal("not an arithmetic operator"))?;
    let bits = matches!(
      operation,
      Arithmetic::BitAnd
        | Arithmetic::BitOr
        | Arithmetic::BitXor
        | Arithmetic::ShiftLeft
        | Arithmetic::ShiftRight
    );
    let valid = if bits { number::is_integer(left) } else { number::is_number(left) };
    if left != right || !valid {
      let wanted = match (operator, bits) {
        (BinaryOperator::Add, _) => "two numbers or two strings",
        (_, true) => "two integers",
        _ => "two numbers",
      };
      let (first, second) = (self.short_type(left), self.short_type(right));
      let joins = operator == BinaryOperator::Add && (left == types::TEXT || right == types::TEXT);
      let hint = if joins { ". Put them in a text, as in \"{a}{b}\"" } else { "" };
      let message = format!("Operator '{text}' expects {wanted}, found {first} and {second}{hint}");
      return Err(error(span, "C204", message));
    }
    self.emit(Op::Arithmetic(operation), left, span);
    Ok(left)
  }

  pub(crate) fn logical(
    &mut self,
    left: Type,
    operator: BinaryOperator,
    right: &'t Expr,
    mark: Span,
  ) -> Result<Type> {
    let both = operator == BinaryOperator::And;
    // The right side may not run, so it cannot transfer outer variables.
    let floor = self.move_floor;
    self.move_floor = self.locals.len();
    let (body, right) = self.nested(|checker| checker.expression(right))?;
    self.move_floor = floor;
    let op = if both { Op::And(body) } else { Op::Or(body) };
    self.emit(op, types::BOOLEAN, mark);
    if left != types::BOOLEAN || right != types::BOOLEAN {
      let text = operator_text(operator);
      let (first, second) = (self.short_type(left), self.short_type(right));
      let message = format!("Operator '{text}' expects two bool, found {first} and {second}");
      return Err(error(mark, "C204", message));
    }
    Ok(types::BOOLEAN)
  }

  /// The left side starts at `first` in the region. A constant result stays
  /// adaptable.
  pub(crate) fn binary(
    &mut self,
    left: Type,
    operator: BinaryOperator,
    right: &'t Expr,
    mark: Span,
    first: usize,
    constant: &mut bool,
  ) -> Result<Type> {
    let first = Literal { constant: *constant, first, last: self.region.len() };
    let group = self.origin;
    *constant = false;
    if matches!(operator, BinaryOperator::And | BinaryOperator::Or) {
      self.logical(left, operator, right, mark)?;
      self.compared = None;
      self.origin = group;
      return Ok(types::BOOLEAN);
    }
    let comparison = comparison_operator(operator);
    if comparison.is_some() && left >= types::FIRST_ENUM {
      return self.compare(left, operator, right, mark);
    }
    let interface = operator_interface(operator);
    let choices = match interface {
      Some(name) => self.operator_methods(left, name)?,
      None => Vec::new(),
    };
    let right_type = match choices.first().and_then(|choice| choice.arguments.first().copied()) {
      Some(wanted) if choices.len() == 1 && left >= types::FIRST_ENUM => {
        let outer = self.expected;
        self.expected = self.layout(wanted);
        let value = self.expression(right)?;
        self.expected = outer;
        value
      }
      _ => self.expression(right)?,
    };
    let other = self.origin;
    let second = self.literal;
    self.compared = None;
    let mut left = left;
    let mut right_type = right_type;
    if left >= types::FIRST_ENUM || right_type >= types::FIRST_ENUM {
      let mut choices = choices;
      let mut chosen = self.choose(&choices, right_type, second);
      if let Some(name) = interface
        && chosen == choices.len()
        && first.constant
        && left == types::INTEGER
      {
        // In 2 * vector, the number can be a float.
        choices = self.operator_methods(types::F64, name)?;
        chosen = self.choose(&choices, right_type, second);
        if chosen < choices.len() {
          left = self.adapt(left, first, types::F64)?;
        }
      }
      if let Some(choice) = choices.get(chosen) {
        let wanted = *choice.arguments.first().ok_or_else(|| internal("an operator without its type"))?;
        let value = self.adapt(right_type, second, wanted)?;
        self.as_expected(value, wanted, right.whole())?;
        self.escape(group);
        self.escape(other);
        return self.call_method(choice.method.clone(), left, mark);
      }
      self.reject_parameter(left, "operate with it", mark)?;
      self.reject_parameter(right_type, "operate with it", mark)?;
      if let Some(name) = interface
        && (self.is_named(left) || self.is_named(right_type))
      {
        let (to, from) = (self.type_text(right_type), self.type_text(left));
        let (to, from) = (clip(&to, 90), clip(&from, 90));
        let text = operator_text(operator);
        return Err(error(mark, "C204", format!("'{text}' needs 'impl {name}<{to}> for {from}'")));
      }
    }
    self.unify(&mut left, first, &mut right_type, second)?;
    self.widen_integer(&mut left, first, &mut right_type, mark);
    self.origin = group;
    let Some(comparison) = comparison else {
      *constant = first.constant && second.constant;
      return self.arithmetic(left, right_type, operator, mark);
    };
    require_same_number(left, right_type, operator_text(operator), mark)?;
    let equality = matches!(comparison, Comparison::Equal | Comparison::Different);
    if left != right_type || left >= types::VOID || (left == types::BOOLEAN && !equality) {
      return Err(self.cannot_compare(left, right_type, mark));
    }
    self.emit(Op::Compare { operator: comparison, operand: left }, types::BOOLEAN, mark);
    Ok(types::BOOLEAN)
  }

  /// A decimal holds every integer, so an integer beside it becomes one.
  fn widen_integer(&mut self, left: &mut Type, first: Literal, right: &mut Type, mark: Span) {
    if *left == types::DECIMAL && number::is_integer(*right) {
      self.emit(Op::Convert { from: *right }, types::DECIMAL, mark);
      *right = types::DECIMAL;
    } else if *right == types::DECIMAL && number::is_integer(*left) {
      let convert = Instruction { op: Op::Convert { from: *left }, ty: types::DECIMAL, span: mark };
      self.region.insert(first.last, convert);
      *left = types::DECIMAL;
    }
  }

  /// The value of `a += b`, with `a` already on the stack.
  pub(crate) fn compound(
    &mut self,
    left: Type,
    operator: BinaryOperator,
    value: &'t Expr,
    mark: Span,
  ) -> Result<Type> {
    if left < types::FIRST_ENUM {
      let mut right = self.expected_expression(value, left)?;
      if left == types::DECIMAL && number::is_integer(right) {
        self.emit(Op::Convert { from: right }, left, mark);
        right = left;
      }
      return self.arithmetic(left, right, operator, mark);
    }
    let mut constant = false;
    self.binary(left, operator, value, mark, 0, &mut constant)
  }
}

pub(crate) fn require_same_number(left: Type, right: Type, operator: &str, span: Span) -> Result<()> {
  if left == right || !number::is_number(left) || !number::is_number(right) {
    return Ok(());
  }
  let (from_right, from_left) = (contains_all(right, left), contains_all(left, right));
  let (first, second) = (number_name(left)?, number_name(right)?);
  let start = format!("Operator '{operator}' got {first} and {second}.");
  // Only in `a += b`, because an integer beside a decimal becomes one.
  if right == types::DECIMAL && number::is_integer(left) {
    return Err(error(span, "C295", format!("{start} The result is a decimal and does not fit in {first}")));
  }
  if left == types::DECIMAL || right == types::DECIMAL {
    let more = "A float is not exact. Give its variable the type decimal, as in 'let x: decimal = 0.1;'";
    return Err(error(span, "C295", format!("{start} {more}")));
  }
  if !from_right && !from_left {
    return Err(error(span, "C295", format!("{start} Convert both sides to one type")));
  }
  // Suggest the direction that always succeeds.
  let mut target =
    if from_right && !(number::is_float(right) && !number::is_float(left)) { left } else { right };
  if number::is_float(left) && number::is_float(right) {
    target = types::F64;
  }
  let target = number_name(target)?;
  Err(error(span, "C295", format!("{start} Convert one side with {target}(...)")))
}

pub(crate) fn number_name(ty: Type) -> Result<&'static str> {
  number::name(ty).ok_or_else(|| internal("a type that is not a number has no name"))
}

fn operator_text(operator: BinaryOperator) -> &'static str {
  match operator {
    BinaryOperator::Add => "+",
    BinaryOperator::Subtract => "-",
    BinaryOperator::Multiply => "*",
    BinaryOperator::Divide => "/",
    BinaryOperator::Remainder => "%",
    BinaryOperator::BitAnd => "&",
    BinaryOperator::BitOr => "|",
    BinaryOperator::BitXor => "^",
    BinaryOperator::ShiftLeft => "<<",
    BinaryOperator::ShiftRight => ">>",
    BinaryOperator::And => "&&",
    BinaryOperator::Or => "||",
    BinaryOperator::Equal => "==",
    BinaryOperator::Different => "!=",
    BinaryOperator::Less => "<",
    BinaryOperator::LessEqual => "<=",
    BinaryOperator::Greater => ">",
    BinaryOperator::GreaterEqual => ">=",
  }
}

fn operator_interface(operator: BinaryOperator) -> Option<&'static str> {
  match operator {
    BinaryOperator::Add => Some("Add"),
    BinaryOperator::Subtract => Some("Sub"),
    BinaryOperator::Multiply => Some("Mul"),
    BinaryOperator::Divide => Some("Div"),
    BinaryOperator::Remainder => Some("Rem"),
    _ => None,
  }
}

fn arithmetic_operator(operator: BinaryOperator) -> Option<Arithmetic> {
  Some(match operator {
    BinaryOperator::Add => Arithmetic::Add,
    BinaryOperator::Subtract => Arithmetic::Subtract,
    BinaryOperator::Multiply => Arithmetic::Multiply,
    BinaryOperator::Divide => Arithmetic::Divide,
    BinaryOperator::Remainder => Arithmetic::Remainder,
    BinaryOperator::BitAnd => Arithmetic::BitAnd,
    BinaryOperator::BitOr => Arithmetic::BitOr,
    BinaryOperator::BitXor => Arithmetic::BitXor,
    BinaryOperator::ShiftLeft => Arithmetic::ShiftLeft,
    BinaryOperator::ShiftRight => Arithmetic::ShiftRight,
    _ => return None,
  })
}

pub(crate) fn comparison_operator(operator: BinaryOperator) -> Option<Comparison> {
  Some(match operator {
    BinaryOperator::Equal => Comparison::Equal,
    BinaryOperator::Different => Comparison::Different,
    BinaryOperator::Less => Comparison::Less,
    BinaryOperator::LessEqual => Comparison::LessEqual,
    BinaryOperator::Greater => Comparison::Greater,
    BinaryOperator::GreaterEqual => Comparison::GreaterEqual,
    _ => return None,
  })
}
