//! The first part of an expression.

use crate::base::{error, internal};
use crate::packs::misplaced_spread;
use crate::state::{Chain, Checker, Exits, Kind, LargeLiteral};
use peak_bytecode::program::{Type, types};
use peak_ir::Op;
use peak_source::Result;
use peak_syntax::ast::{Expr, ExprKind, ItemKind};

impl<'t> Checker<'t> {
  pub(crate) fn primary(&mut self, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    match &node.kind {
      ExprKind::Integer { number, negative } => Ok(self.integer(*number, *negative, node)),
      ExprKind::Float(value, text) => {
        self.emit(Op::Real { value: *value, text: text.clone() }, types::F64, node.start);
        self.literal.constant = true;
        Ok(types::F64)
      }
      ExprKind::Character(value) => {
        let number = i64::from(u32::from(*value));
        self.emit(Op::Integer { number, large: None }, types::CHAR, node.start);
        Ok(types::CHAR)
      }
      ExprKind::List(_) => self.list_literal(node, self.expected),
      ExprKind::Fill { .. } => self.fill_literal(node, self.expected),
      ExprKind::Tuple(_) => {
        let ty = self.tuple_literal(node, self.expected)?;
        Ok(self.fresh(ty))
      }
      ExprKind::Text(text) => {
        self.emit(Op::Text(text.clone()), types::TEXT, node.start);
        Ok(types::TEXT)
      }
      ExprKind::Boolean(value) => {
        self.emit(Op::Boolean(*value), types::BOOLEAN, node.start);
        Ok(types::BOOLEAN)
      }
      ExprKind::Interpolation(_) => self.interpolation(node),
      ExprKind::Unary { .. } => self.unary(node),
      ExprKind::Type(written) => {
        let ty = self.annotation(written)?;
        self.constructor(ty, false, chain, written.name.after)
      }
      ExprKind::Struct { .. } => self.struct_value(node, chain),
      ExprKind::Spread { .. } => Err(misplaced_spread(node)),
      ExprKind::Named { name, .. } => {
        let message = "Only a function or method that a program declares takes arguments by name";
        Err(error(name.span, "C331", message))
      }
      ExprKind::Mock { .. } => {
        let ty = self.mock_literal(node)?;
        Ok(self.fresh(ty))
      }
      ExprKind::Lambda(_) => {
        if self.kind(self.expected) != Some(Kind::Function) {
          return self.lambda(node, None);
        }
        // The parameters and then the result.
        let known: Vec<Type> = self.members(self.expected).iter().map(|member| member.payload).collect();
        self.lambda(node, Some(&known))
      }
      ExprKind::Match { .. } => {
        let mut exits = Exits::NONE;
        self.match_value(node, false, &mut exits)
      }
      ExprKind::Using { .. } | ExprKind::Block(_) => {
        let mut exits = Exits::NONE;
        self.scoped_value(node, Some(chain), false, &mut exits)
      }
      _ => self.name_expression(node, chain),
    }
  }

  fn integer(&mut self, number: u64, negative: bool, node: &Expr) -> Type {
    let bits = if negative { number.wrapping_neg() } else { number };
    let large = (!negative && number > i64::MAX as u64).then(|| {
      self.large_literals.push(LargeLiteral { span: node.start, is_integer: true });
      (self.large_literals.len() - 1) as u32
    });
    self.emit(Op::Integer { number: bits.cast_signed(), large }, types::INTEGER, node.start);
    self.literal.constant = true;
    types::INTEGER
  }

  /// `Name { ... }` or `struct { ... }`.
  fn struct_value(&mut self, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    let ExprKind::Struct { name, ty: written, .. } = &node.kind else {
      return Err(internal("not a struct literal"));
    };
    let Some(name) = name else {
      let ty = self.anonymous_literal(node)?;
      return Ok(self.fresh(ty));
    };
    let generic = self.find_generic(&name.text);
    self.note_type(name);
    if written.is_some() && generic.is_none() {
      let message = format!("'{}' has no type parameters", name.text);
      return Err(error(node.start, "C315", message));
    }
    let open =
      written.is_none() && generic.is_some_and(|id| matches!(self.generics[id].item.kind, ItemKind::Type(_)));
    let ty = match generic {
      Some(id) if open => self.generics[id].this.ok_or_else(|| internal("a generic type without type"))?,
      Some(id) => match written {
        Some(written) => self.applied_type(id, &written.name, crate::types::written_arguments(written))?,
        None => self.applied_type(id, name, &[])?,
      },
      None => self.named_type(name)?,
    };
    self.reject_parameter(ty, "construct it", node.start)?;
    if !self.is_struct(ty) {
      return Err(error(node.start, "C001", format!("Unknown variable '{}'", name.text)));
    }
    if self.is_tuple(ty) {
      return Err(error(node.start, "C297", "Write a tuple as (a, b)"));
    }
    let hint = self.final_type(chain);
    let (ty, open) = match self.born_readonly(ty, open, hint, node.start)? {
      Some(readonly) => (readonly, false),
      None => (self.layout(ty), open),
    };
    let value = self.struct_literal(ty, open, hint, node)?;
    Ok(self.fresh(value))
  }
}
