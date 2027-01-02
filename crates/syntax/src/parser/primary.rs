//! The expressions that start other expressions: values, names and literals.

use peak_source::Result;

use super::Parser;
use super::expressions::POSTFIX_ONLY;
use crate::ast::{Expr, ExprKind, FieldValue, Name, TypeNode, UnaryOperator};
use crate::lexer::TokenKind;

impl Parser<'_> {
  pub(super) fn primary(&mut self) -> Result<Expr> {
    let mut result = match self.current.kind {
      TokenKind::OpenParen => return self.parenthesized(),
      TokenKind::Text | TokenKind::LongText => self.string_literal()?,
      TokenKind::OpenBracket => self.list_literal()?,
      TokenKind::Integer(_) | TokenKind::Float(_) => self.number_literal(false)?,
      TokenKind::Character(value) => {
        let result = self.node(ExprKind::Character(value));
        self.advance()?;
        result
      }
      TokenKind::Minus | TokenKind::Bang | TokenKind::Tilde => self.unary()?,
      TokenKind::Label => {
        return Err(self.fail("C005", "A char holds one character. Write text with double quotes"));
      }
      TokenKind::OpenBrace => {
        let mut result = self.node(ExprKind::Boolean(false));
        result.kind = ExprKind::Block(self.value_body()?);
        result
      }
      TokenKind::Identifier => self.named_value()?,
      TokenKind::Hash => self.macro_call()?,
      _ => return Err(self.missing("C104", "Expected an expression")),
    };
    self.finish(&mut result);
    Ok(result)
  }

  /// A value between parentheses or a tuple.
  fn parenthesized(&mut self) -> Result<Expr> {
    let mut tuple = self.node(ExprKind::Boolean(false));
    self.advance()?;
    let mut inner = self.expression(0)?;
    if self.at(TokenKind::Comma) {
      let mut values = vec![inner];
      while self.take(TokenKind::Comma)? && (!self.at(TokenKind::CloseParen) || values.len() == 1) {
        values.push(self.expression(0)?);
      }
      tuple.kind = ExprKind::Tuple(values);
      inner = tuple;
    }
    self.expect(TokenKind::CloseParen)?;
    self.finish(&mut inner);
    Ok(inner)
  }

  fn named_value(&mut self) -> Result<Expr> {
    if self.word("match") {
      return self.match_expression();
    }
    if self.word("async") && self.peek_kind() == TokenKind::OpenBrace {
      return self.async_block();
    }
    if self.word("yield") && self.peek_kind() == TokenKind::Star {
      return self.delegated_value();
    }
    if self.word("using") && self.peek_kind() == TokenKind::Identifier {
      return self.using();
    }
    if self.at_shape() {
      let is_record = self.word("record");
      let mut result = self.node(ExprKind::Boolean(false));
      self.advance()?;
      let fields = self.struct_fields(&mut result, true)?;
      result.kind = ExprKind::Struct { is_record, name: None, ty: None, spread: None, fields };
      return Ok(result);
    }
    if self.word("mock") && self.peek_kind() == TokenKind::Identifier {
      let mut result = self.node(ExprKind::Boolean(false));
      self.advance()?;
      let interface = Box::new(self.named_node()?);
      let fields = self.struct_fields(&mut result, false)?;
      result.kind = ExprKind::Mock { interface, fields };
      return Ok(result);
    }
    if self.struct_name()
      && (self.peek_kind() == TokenKind::OpenBrace || self.generic_before(&[TokenKind::OpenBrace]))
    {
      return self.struct_literal();
    }
    if self.word("true") || self.word("false") {
      let result = self.node(ExprKind::Boolean(self.word("true")));
      self.advance()?;
      return Ok(result);
    }
    let mut result = self.node(ExprKind::Boolean(false));
    if self.generic_name() && self.peek_kind() == TokenKind::Less {
      result.kind = ExprKind::Type(Box::new(self.annotation()?));
      return Ok(result);
    }
    let generic = self.generic_before(&[TokenKind::OpenParen, TokenKind::Dot]);
    let (name, ty) = self.typed_name(generic, Self::take_name)?;
    if self.at(TokenKind::LongText) {
      let message = "A text cannot go after a name";
      return Err(crate::error(result.start, "C104", message));
    }
    result.kind = ExprKind::Name { name, ty };
    Ok(result)
  }

  fn using(&mut self) -> Result<Expr> {
    let mut result = self.node(ExprKind::Boolean(false));
    self.advance()?;
    let name = self.identifier()?;
    self.expect(TokenKind::Assign)?;
    let value = Box::new(self.expression(0)?);
    let body = if self.at(TokenKind::OpenBrace) { Some(self.value_body()?) } else { None };
    result.kind = ExprKind::Using { name, value, body };
    Ok(result)
  }

  /// A name, with its type arguments if `generic`.
  pub(super) fn typed_name(
    &mut self,
    generic: bool,
    plain: fn(&mut Self) -> Result<Name>,
  ) -> Result<(Name, Option<Box<TypeNode>>)> {
    if !generic {
      return Ok((plain(self)?, None));
    }
    let ty = self.named_node()?;
    Ok((ty.name.clone(), Some(Box::new(ty))))
  }

  fn struct_literal(&mut self) -> Result<Expr> {
    let mut result = self.node(ExprKind::Boolean(false));
    let generic = self.peek_kind() == TokenKind::Less;
    let (name, ty) = self.typed_name(generic, Self::take_name)?;
    self.expect(TokenKind::OpenBrace)?;
    let mut spread = None;
    if self.take(TokenKind::Spread)? {
      spread = Some(Box::new(self.expression(0)?));
      if !self.at(TokenKind::CloseBrace) {
        self.expect(TokenKind::Comma)?;
      }
    }
    let fields = self.field_values(&mut result)?;
    result.kind = ExprKind::Struct { is_record: false, name: Some(name), ty, spread, fields };
    Ok(result)
  }

  /// Reads `{ name: value }` and sets the close of the literal.
  fn struct_fields(&mut self, literal: &mut Expr, anonymous: bool) -> Result<Vec<FieldValue>> {
    self.expect(TokenKind::OpenBrace)?;
    if self.at(TokenKind::Spread) {
      return Err(self.fail("C255", "'...' needs the name of a struct, as in User { ...user }"));
    }
    if anonymous && self.at(TokenKind::CloseBrace) {
      return Err(self.fail("C255", "Expected at least one field"));
    }
    self.field_values(literal)
  }

  fn field_values(&mut self, literal: &mut Expr) -> Result<Vec<FieldValue>> {
    let mut fields = Vec::new();
    while !self.at(TokenKind::CloseBrace) {
      if self.at(TokenKind::Spread) {
        return Err(self.fail("C255", "'...' goes once and before the other fields"));
      }
      let mut value = self.node(ExprKind::Boolean(false));
      let name = self.identifier()?;
      if matches!(self.current.kind, TokenKind::Comma | TokenKind::CloseBrace) {
        // `{ name }` takes the variable of that name.
        value.kind = ExprKind::Name { name: name.clone(), ty: None };
        self.finish(&mut value);
      } else {
        self.expect(TokenKind::Colon)?;
        value = self.expression(0)?;
      }
      fields.push(FieldValue { name, value });
      if !self.take(TokenKind::Comma)? {
        break;
      }
    }
    literal.close = self.current.span;
    self.expect(TokenKind::CloseBrace)?;
    Ok(fields)
  }

  pub(super) fn number_literal(&mut self, negative: bool) -> Result<Expr> {
    let kind = match self.current.kind {
      TokenKind::Float(real) => {
        let sign = if negative { "-" } else { "" };
        let text = self.lexer.text_at(self.current.span).unwrap_or_default();
        let text = sign.to_owned() + &text.replace('_', "");
        ExprKind::Float(if negative { -real } else { real }, text.into())
      }
      TokenKind::Integer(number) => {
        if negative && number > i64::MIN.unsigned_abs() {
          return Err(self.fail("C003", "Integer out of range"));
        }
        ExprKind::Integer { number, negative }
      }
      _ => return Err(self.missing("C104", "Expected an expression")),
    };
    let result = self.node(kind);
    self.advance()?;
    Ok(result)
  }

  /// `-value`, `!value` or `~value`. A negative number is one value.
  pub(super) fn unary(&mut self) -> Result<Expr> {
    let operator = match self.current.kind {
      TokenKind::Minus => UnaryOperator::Negate,
      TokenKind::Bang => UnaryOperator::Not,
      TokenKind::Tilde => UnaryOperator::BitNot,
      _ => return Err(self.missing("C104", "Expected an expression")),
    };
    let mut result = self.node(ExprKind::Boolean(false));
    self.advance()?;
    let number = matches!(self.current.kind, TokenKind::Integer(_) | TokenKind::Float(_));
    if operator == UnaryOperator::Negate && number {
      let mut number = self.number_literal(true)?;
      number.start = result.start;
      return Ok(number);
    }
    let value = Box::new(self.expression(POSTFIX_ONLY)?);
    result.kind = ExprKind::Unary { operator, value };
    Ok(result)
  }

  /// `[a, b]` or `[value; count]`.
  fn list_literal(&mut self) -> Result<Expr> {
    let mut result = self.node(ExprKind::Boolean(false));
    self.advance()?;
    let mut values = Vec::new();
    let mut fill = None;
    while !self.at(TokenKind::CloseBracket) {
      let value = self.expression(0)?;
      if values.is_empty() && self.take(TokenKind::Semicolon)? {
        let count = Box::new(self.expression(0)?);
        fill = Some(ExprKind::Fill { value: Box::new(value), count });
        break;
      }
      values.push(value);
      if !self.take(TokenKind::Comma)? {
        break;
      }
    }
    result.close = self.current.span;
    self.expect(TokenKind::CloseBracket)?;
    result.kind = fill.unwrap_or(ExprKind::List(values));
    Ok(result)
  }
}
