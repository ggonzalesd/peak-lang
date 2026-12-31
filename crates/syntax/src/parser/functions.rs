//! Functions, methods and their parameters.

use std::rc::Rc;

use peak_source::Result;

use super::Parser;
use crate::ast::{
  FunctionNode, Name, Parameter, Statement, StatementKind, Text, Transfer, TypeNode, TypeParameter,
};
use crate::error;
use crate::lexer::TokenKind;

/// Where a function is declared and what was written before `fn`.
#[derive(Clone, Default)]
pub(super) struct Declaration {
  pub owner: Option<Name>,
  pub is_static: bool,
  pub is_private: bool,
  pub is_native: bool,
  pub is_async: bool,
  pub in_interface: bool,
}

impl Parser<'_> {
  pub(super) fn function(&mut self, declaration: Declaration) -> Result<FunctionNode> {
    let name = self.identifier()?;
    let generics = self.type_parameters()?;
    self.expect(TokenKind::OpenParen)?;
    let first = self.current.span;
    let parameters = self.parameters(&declaration, &name, &generics)?;
    if !self.take(TokenKind::Arrow)? {
      return Err(self.fail("C107", "Expected '->'"));
    }
    let result = Some(self.annotation()?);
    let error = if self.take(TokenKind::Bang)? { Some(self.annotation()?) } else { None };
    let mut is_required = false;
    let mut body = Vec::new();
    if declaration.in_interface && self.take(TokenKind::Semicolon)? {
      is_required = true;
    } else if declaration.is_native {
      self.expect(TokenKind::Semicolon)?;
    } else {
      body = self.block()?;
    }
    let Declaration { owner, is_static, is_private, is_native, is_async, .. } = declaration;
    Ok(FunctionNode {
      name,
      owner,
      is_static,
      is_private,
      is_native,
      is_async,
      is_default: false,
      is_required,
      first,
      generics,
      parameters,
      result,
      error,
      body,
      after: self.current.span,
    })
  }

  /// The parameters of `function`, after the opening parenthesis.
  fn parameters(
    &mut self,
    declaration: &Declaration,
    function: &Name,
    generics: &[TypeParameter],
  ) -> Result<Vec<Parameter>> {
    let mut parameters: Vec<Parameter> = Vec::new();
    if self.take(TokenKind::CloseParen)? {
      return Ok(parameters);
    }
    loop {
      let receiver = self.word("this");
      let name = self.identifier()?;
      let method = declaration.owner.is_some() && !declaration.is_static;
      if receiver && method && parameters.is_empty() && self.at(TokenKind::Colon) {
        return Err(self.fail("C262", "The type of 'this' is inferred from impl"));
      }
      let mut parameter = Parameter { name, ty: None, fallback: None };
      if !receiver || self.at(TokenKind::Colon) {
        self.expect(TokenKind::Colon)?;
        parameter.ty = Some(self.annotation()?);
        if declaration.in_interface && self.at(TokenKind::Assign) {
          let message = "The method of an interface cannot have default values. Write them in each impl";
          return Err(self.fail("C331", message));
        }
        if self.take(TokenKind::Assign)? {
          let value =
            self.default_value(declaration, function, generics, &parameter.name, parameter.ty.clone())?;
          parameter.fallback = Some(Rc::new(value));
        } else if parameters.last().is_some_and(|last| last.fallback.is_some()) {
          let name = &parameter.name;
          let message =
            format!("'{}' also needs a default value, because it goes after one that has it", name.text);
          return Err(error(name.span, "C331", message));
        }
      }
      parameters.push(parameter);
      if !self.take(TokenKind::Comma)? {
        break;
      }
    }
    self.expect(TokenKind::CloseParen)?;
    Ok(parameters)
  }

  /// Each call without the argument calls this function to get its value.
  fn default_value(
    &mut self,
    declaration: &Declaration,
    function: &Name,
    generics: &[TypeParameter],
    parameter: &Name,
    result: Option<TypeNode>,
  ) -> Result<FunctionNode> {
    let mut name = parameter.clone();
    name.text = Text::from(format!("{} of {}", parameter.text, function.text));
    let first = self.current.span;
    let value = Transfer::Value(self.expression(0)?);
    let body = vec![Statement { start: first, kind: StatementKind::Return(Some(value)) }];
    Ok(FunctionNode {
      name,
      owner: declaration.owner.clone(),
      is_static: true,
      is_private: false,
      is_native: false,
      is_async: false,
      is_default: true,
      is_required: false,
      first,
      generics: generics.to_vec(),
      parameters: Vec::new(),
      result,
      error: None,
      body,
      after: self.current.span,
    })
  }
}
