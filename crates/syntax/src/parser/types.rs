//! Type annotations and type parameters.

use peak_source::{Result, Span};

use super::{MAX_BLOCKS, MAX_TAGS, Parser};
use crate::ast::{Member, Name, Text, TypeKind, TypeNode, TypeParameter};
use crate::lexer::TokenKind;

/// A node that has no token of its own, such as a tuple.
pub(super) fn unnamed(span: Span) -> Name {
  Name { text: Text::from(""), span, after: Span::default() }
}

pub(super) fn member(name: Name, ty: TypeNode) -> Member {
  Member {
    name,
    ty: Some(ty),
    payload: Vec::new(),
    is_private: false,
    readonly: false,
    label: None,
    written: Text::default(),
    notes: Vec::new(),
  }
}

impl Parser<'_> {
  fn enter_shape(&mut self) -> Result<()> {
    self.shape_depth += 1;
    if self.shape_depth > MAX_BLOCKS {
      return Err(self.fail("C106", "Type nesting limit exceeded"));
    }
    Ok(())
  }

  /// Reads `<A, B>`. The name ends after them.
  pub(super) fn type_arguments(&mut self, name: &mut Name) -> Result<Vec<TypeNode>> {
    self.enter_shape()?;
    self.expect(TokenKind::Less)?;
    let mut arguments = Vec::new();
    loop {
      arguments.push(self.type_argument()?);
      self.reject_limit()?;
      if !self.take(TokenKind::Comma)? || self.at(TokenKind::Greater) {
        break;
      }
    }
    self.expect(TokenKind::Greater)?;
    name.after = self.current.span;
    self.shape_depth -= 1;
    Ok(arguments)
  }

  /// A type that is used has no limits: only the place that declares it.
  fn reject_limit(&self) -> Result<()> {
    match self.at(TokenKind::Colon) {
      true => Err(self.fail("C100", "Write the limit where the parameter is declared, as in impl<T: Limit>")),
      false => Ok(()),
    }
  }

  /// A type, or `T ! E` as in `Task<T ! E>` and `Option<T ! E>`.
  fn type_argument(&mut self) -> Result<TypeNode> {
    let success = self.annotation()?;
    if !self.take(TokenKind::Bang)? {
      return Ok(success);
    }
    let mut name = success.name.clone();
    let arguments = vec![success, self.annotation()?];
    name.after = self.current.span;
    Ok(TypeNode { name, kind: TypeKind::Family { arguments }, frozen: Vec::new() })
  }

  pub(super) fn named_node(&mut self) -> Result<TypeNode> {
    if !self.at(TokenKind::Identifier) {
      return Err(self.missing("C101", "Expected an identifier"));
    }
    let mut name = self.take_name()?;
    let arguments = if self.at(TokenKind::Less) { self.type_arguments(&mut name)? } else { Vec::new() };
    Ok(TypeNode { name, kind: TypeKind::Name { arguments }, frozen: Vec::new() })
  }

  /// Names declared between `<` and `>`, as in `<T: Show + Ordered, readonly U, ...A>`.
  pub(super) fn type_parameter(&mut self) -> Result<TypeParameter> {
    let is_readonly =
      self.word("readonly") && matches!(self.peek_kind(), TokenKind::Identifier | TokenKind::Spread);
    if is_readonly {
      self.advance()?;
    }
    let is_pack = self.take(TokenKind::Spread)?;
    let name = self.identifier()?;
    if is_pack && self.at(TokenKind::Colon) {
      return Err(self.fail("C371", "A list of types has no limits. It only can be '<readonly ...A>'"));
    }
    let mut bounds = Vec::new();
    if self.take(TokenKind::Colon)? {
      loop {
        bounds.push(self.named_node()?);
        if !self.take(TokenKind::Plus)? {
          break;
        }
      }
    }
    Ok(TypeParameter { name, is_readonly, is_pack, bounds })
  }

  pub(super) fn type_parameters(&mut self) -> Result<Vec<TypeParameter>> {
    let mut parameters = Vec::new();
    if !self.take(TokenKind::Less)? {
      return Ok(parameters);
    }
    loop {
      let start = self.current.span;
      let parameter = self.type_parameter()?;
      if parameter.is_pack && parameters.iter().any(|other: &TypeParameter| other.is_pack) {
        return Err(crate::error(start, "C371", "Only one parameter can be a list of types"));
      }
      parameters.push(parameter);
      if !self.take(TokenKind::Comma)? || self.at(TokenKind::Greater) {
        break;
      }
    }
    self.expect(TokenKind::Greater)?;
    Ok(parameters)
  }

  /// The `from` of `body: from Body`, before the type.
  pub(super) fn converts(&mut self) -> Result<bool> {
    let found = self.word("from") && matches!(self.peek_kind(), TokenKind::Identifier | TokenKind::OpenParen);
    if found {
      self.advance()?;
    }
    Ok(found)
  }

  /// Lists and arrays add their brackets after the element type.
  pub(super) fn annotation(&mut self) -> Result<TypeNode> {
    if self.word("readonly") && matches!(self.peek_kind(), TokenKind::Identifier | TokenKind::OpenParen) {
      return self.readonly_type();
    }
    let mut ty = self.simple_annotation()?;
    let mut depth = 0;
    while self.at(TokenKind::OpenBracket) {
      if depth == MAX_BLOCKS {
        return Err(self.fail("C106", "Type nesting limit exceeded"));
      }
      depth += 1;
      let mut name = unnamed(ty.name.span);
      self.advance()?;
      let mut length = None;
      if let TokenKind::Integer(number) = self.current.kind {
        if number == 0 || number > u64::from(u32::MAX) {
          let message = format!("An array needs between 1 and {} values", u32::MAX);
          return Err(self.fail("C300", message));
        }
        length = Some(number);
        self.advance()?;
      }
      self.expect(TokenKind::CloseBracket)?;
      name.after = self.current.span;
      ty = TypeNode { name, kind: TypeKind::List { element: Box::new(ty), length }, frozen: Vec::new() };
    }
    Ok(ty)
  }

  /// It protects the whole type after it, as in `readonly int[][]`.
  fn readonly_type(&mut self) -> Result<TypeNode> {
    let mut name = self.take_name()?;
    let inner = self.annotation()?;
    name.after = self.current.span;
    Ok(TypeNode { name, kind: TypeKind::Readonly(Box::new(inner)), frozen: Vec::new() })
  }

  fn simple_annotation(&mut self) -> Result<TypeNode> {
    if self.at(TokenKind::Spread) {
      let message = "'...' goes before a type only in 'fn(...A) -> R'. Here write 'A', without it";
      return Err(self.fail("C371", message));
    }
    if self.at_shape() {
      return self.shape_type();
    }
    if self.word("fn") && self.peek_kind() == TokenKind::OpenParen {
      return self.function_type();
    }
    if self.at(TokenKind::OpenParen) {
      return self.tuple_type();
    }
    if !self.at(TokenKind::Identifier) {
      return Err(self.missing("C213", "Expected a type"));
    }
    if self.generic_name() {
      return self.family_type();
    }
    self.name_type()
  }

  fn shape_type(&mut self) -> Result<TypeNode> {
    self.enter_shape()?;
    let is_record = self.word("record");
    let name = self.take_name()?;
    self.expect(TokenKind::OpenBrace)?;
    if self.at(TokenKind::CloseBrace) {
      return Err(self.fail("C255", "Expected at least one field"));
    }
    let mut fields = Vec::new();
    loop {
      let field = self.identifier()?;
      self.expect(TokenKind::Colon)?;
      fields.push(member(field, self.annotation()?));
      if !self.take(TokenKind::Comma)? || self.at(TokenKind::CloseBrace) {
        break;
      }
    }
    self.expect(TokenKind::CloseBrace)?;
    self.shape_depth -= 1;
    Ok(TypeNode { name, kind: TypeKind::Shape { is_record, fields }, frozen: Vec::new() })
  }

  fn function_type(&mut self) -> Result<TypeNode> {
    self.enter_shape()?;
    let mut name = self.take_name()?;
    self.advance()?;
    let mut parameters = Vec::new();
    while !self.at(TokenKind::CloseParen) {
      let spread = self.at(TokenKind::Spread).then(|| unnamed(self.current.span));
      if let Some(name) = spread {
        self.advance()?;
        let kind = TypeKind::Spread(Box::new(self.named_node()?));
        parameters.push(TypeNode { name, kind, frozen: Vec::new() });
        self.take(TokenKind::Comma)?;
        if !self.at(TokenKind::CloseParen) {
          return Err(self.fail("C371", "A list of types goes after the other parameters"));
        }
        break;
      }
      parameters.push(self.annotation()?);
      if !self.take(TokenKind::Comma)? {
        break;
      }
    }
    self.expect(TokenKind::CloseParen)?;
    if !self.take(TokenKind::Arrow)? {
      return Err(self.missing("C107", "Expected '->'"));
    }
    let result = Box::new(self.annotation()?);
    let error = if self.take(TokenKind::Bang)? { Some(Box::new(self.annotation()?)) } else { None };
    name.after = self.current.span;
    self.shape_depth -= 1;
    Ok(TypeNode { name, kind: TypeKind::Function { parameters, result, error }, frozen: Vec::new() })
  }

  fn tuple_type(&mut self) -> Result<TypeNode> {
    self.enter_shape()?;
    let mut name = unnamed(self.current.span);
    self.advance()?;
    let mut values: Vec<Member> = Vec::new();
    loop {
      let value = self.annotation()?;
      self.reject_limit()?;
      // Parentheses separate these types from the brackets of a list.
      if values.is_empty()
        && matches!(value.kind, TypeKind::Function { .. } | TypeKind::Readonly(_))
        && self.take(TokenKind::CloseParen)?
      {
        self.shape_depth -= 1;
        return Ok(value);
      }
      values.push(member(unnamed(Span::default()), value));
      if values.len() == 1 && !self.at(TokenKind::Comma) {
        return Err(self.missing("C100", "Expected ','"));
      }
      if !self.take(TokenKind::Comma)? || self.at(TokenKind::CloseParen) {
        break;
      }
    }
    if values.len() == 1 {
      return Err(self.missing("C213", "Expected a type"));
    }
    self.expect(TokenKind::CloseParen)?;
    name.after = self.current.span;
    self.shape_depth -= 1;
    Ok(TypeNode { name, kind: TypeKind::Tuple { values }, frozen: Vec::new() })
  }

  /// `Option<T>` or `Result<T, E>`.
  fn family_type(&mut self) -> Result<TypeNode> {
    self.annotation_depth += 1;
    if self.annotation_depth > MAX_TAGS {
      return Err(self.fail("C238", "Enum nesting limit exceeded"));
    }
    let option = self.word("Option");
    let mut name = self.take_name()?;
    self.expect(TokenKind::Less)?;
    let mut arguments = vec![if option { self.type_argument()? } else { self.annotation()? }];
    if !option {
      self.expect(TokenKind::Comma)?;
      arguments.push(self.annotation()?);
    }
    self.reject_limit()?;
    self.expect(TokenKind::Greater)?;
    name.after = self.current.span;
    self.annotation_depth -= 1;
    Ok(TypeNode { name, kind: TypeKind::Family { arguments }, frozen: Vec::new() })
  }

  fn name_type(&mut self) -> Result<TypeNode> {
    let primitive = ["int", "void", "string", "bool", "IoError"].iter().any(|name| self.word(name));
    let mut name = self.take_name()?;
    let arguments = if self.at(TokenKind::Less) { self.type_arguments(&mut name)? } else { Vec::new() };
    let mut frozen = Vec::new();
    // A function body can also start immediately after its return type.
    if !primitive && self.at(TokenKind::OpenBrace) && self.peek().is_word("readonly") {
      self.advance()?;
      loop {
        self.keyword("readonly")?;
        frozen.push(self.identifier()?);
        if !self.take(TokenKind::Comma)? || self.at(TokenKind::CloseBrace) {
          break;
        }
      }
      self.expect(TokenKind::CloseBrace)?;
    }
    Ok(TypeNode { name, kind: TypeKind::Name { arguments }, frozen })
  }
}
