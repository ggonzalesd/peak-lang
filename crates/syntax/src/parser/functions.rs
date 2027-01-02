//! Functions, methods and their parameters.

use std::rc::Rc;

use peak_source::Result;

use super::Parser;
use super::bindings::{check_opened, reject_opened};
use crate::ast::{
  Block, FunctionNode, Name, Parameter, Statement, StatementKind, Text, Transfer, TypeNode, TypeParameter,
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
  pub is_parallel: bool,
  pub is_generator: bool,
  pub in_interface: bool,
  pub in_recipe: bool,
}

/// `who` cannot know how many types there will be.
pub(super) fn reject_pack(generics: &[TypeParameter], who: &str) -> Result<()> {
  let Some(found) = generics.iter().find(|parameter| parameter.is_pack) else { return Ok(()) };
  Err(error(found.name.span, "C371", format!("{who} cannot have a list of types")))
}

impl Parser<'_> {
  /// The last value without a semicolon is what the function returns. Without a
  /// result it is one more statement.
  fn function_body(&mut self, gives: bool) -> Result<Block> {
    if !self.at(TokenKind::OpenBrace) {
      return self.block();
    }
    let body = self.returning_body()?;
    let mut statements = body.statements;
    if let Some(value) = body.value {
      let start = value.start;
      let kind = match gives {
        true => StatementKind::Return(Some(Transfer::Value(*value))),
        false => StatementKind::Expression { mark: value.after, value: *value },
      };
      statements.push(Statement { start, kind });
    }
    Ok(statements)
  }

  pub(super) fn function(&mut self, declaration: Declaration) -> Result<FunctionNode> {
    let name = self.identifier()?;
    let generics = self.type_parameters()?;
    if declaration.in_interface {
      reject_pack(&generics, "The method of an interface")?;
    }
    self.expect(TokenKind::OpenParen)?;
    let first = self.current.span;
    let (parameters, opened) = self.parameters(&declaration, &name, &generics)?;
    let yields = self.yielded_type(declaration.is_generator)?;
    let has_result = self.take(TokenKind::Arrow)?;
    if !has_result && !declaration.is_generator {
      return Err(self.missing("C107", "Expected '->'"));
    }
    let converts_result = has_result && self.converts()?;
    let result = if has_result { Some(self.annotation()?) } else { None };
    let error = if self.take(TokenKind::Bang)? { Some(self.annotation()?) } else { None };
    let mut is_required = false;
    let mut body = Vec::new();
    if declaration.in_interface && self.take(TokenKind::Semicolon)? {
      if converts_result {
        let message = "A method without a body returns nothing to convert. Write 'from' in each impl";
        return Err(crate::error(name.span, "C213", message));
      }
      reject_opened(&opened)?;
      is_required = true;
    } else if declaration.is_native {
      self.expect(TokenKind::Semicolon)?;
      reject_opened(&opened)?;
    } else {
      let gives = result.as_ref().is_some_and(|result| &*result.name.text != "void");
      body = self.function_body(gives)?;
      body.splice(0..0, opened);
    }
    let Declaration { owner, is_static, is_private, is_native, is_async, is_parallel, is_generator, .. } =
      declaration;
    Ok(FunctionNode {
      name,
      owner,
      is_static,
      is_private,
      is_native,
      is_async,
      is_parallel,
      is_generator,
      is_default: false,
      is_required,
      foreign: None,
      first,
      generics,
      parameters,
      yields,
      result,
      converts_result,
      error,
      body,
      after: self.current.span,
    })
  }

  /// `yield int`, which goes before the `->` of a generator.
  fn yielded_type(&mut self, is_generator: bool) -> Result<Option<TypeNode>> {
    match (is_generator, self.word("yield")) {
      (false, false) => Ok(None),
      (false, true) => Err(self.fail("C343", "Only a generator has 'yield'. Write 'gen' before its 'fn'")),
      (true, false) => {
        Err(self.missing("C343", "Expected 'yield' and the type of its values, as in 'gen fn f() yield int'"))
      }
      (true, true) => {
        self.advance()?;
        Ok(Some(self.annotation()?))
      }
    }
  }

  /// The parameters of `function`, after the opening parenthesis, and the
  /// statements that take them apart.
  fn parameters(
    &mut self,
    declaration: &Declaration,
    function: &Name,
    generics: &[TypeParameter],
  ) -> Result<(Vec<Parameter>, Vec<Statement>)> {
    let mut parameters: Vec<Parameter> = Vec::new();
    let mut opened = Vec::new();
    if self.take(TokenKind::CloseParen)? {
      return Ok((parameters, opened));
    }
    loop {
      if self.at(TokenKind::Spread) {
        let message = "Only an anonymous function takes '...values'. Here take a list or a tuple";
        return Err(self.fail("C371", message));
      }
      let is_note = declaration.in_recipe && self.take(TokenKind::At)?;
      let receiver = self.word("this");
      let name = self.parameter_name(&mut opened)?;
      let method = declaration.owner.is_some() && !declaration.is_static;
      if receiver && method && parameters.is_empty() && self.at(TokenKind::Colon) {
        return Err(self.fail("C262", "The type of 'this' is inferred from impl"));
      }
      let mut parameter = Parameter { name, ty: None, converts: false, is_note, fallback: None };
      if !receiver || self.at(TokenKind::Colon) {
        self.expect(TokenKind::Colon)?;
        parameter.converts = self.converts()?;
        if parameter.converts && declaration.in_interface {
          return Err(
            self.fail("C213", "The method of an interface takes its exact type. Write 'from' in each impl"),
          );
        }
        parameter.ty = Some(self.annotation()?);
        if declaration.in_interface && self.at(TokenKind::Assign) {
          let message = "The method of an interface cannot have default values. Write them in each impl";
          return Err(self.fail("C331", message));
        }
        if self.take(TokenKind::Assign)? {
          let value = self.default_value(declaration, function, generics, &parameter)?;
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
    check_opened(&parameters, &opened)?;
    Ok((parameters, opened))
  }

  /// Each call without the argument calls this function to get its value.
  fn default_value(
    &mut self,
    declaration: &Declaration,
    function: &Name,
    generics: &[TypeParameter],
    parameter: &Parameter,
  ) -> Result<FunctionNode> {
    let mut name = parameter.name.clone();
    name.text = Text::from(format!("{} of {}", name.text, function.text));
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
      is_parallel: false,
      is_generator: false,
      is_default: true,
      is_required: false,
      foreign: None,
      first,
      generics: generics.to_vec(),
      parameters: Vec::new(),
      yields: None,
      result: parameter.ty.clone(),
      converts_result: parameter.converts,
      error: None,
      body,
      after: self.current.span,
    })
  }
}
