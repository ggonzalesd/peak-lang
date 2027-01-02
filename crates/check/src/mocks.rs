//! Types that implement an interface for the tests. A mock has a field for each
//! method that it answers, with the calls that it received.

use crate::base::{error, internal};
use crate::calls::arguments::only_argument;
use crate::generics::bounds::same_types;
use crate::generics::scope::with_self;
use crate::recovery::consequence;
use crate::state::{Bound, Build, Checker, Function, Implementation, Kind, Mock, Node, Variant};
use crate::types::{insert_field, plain_definition};
use peak_bytecode::program::{FAILURE_TAG, SUCCESS_TAG, Type, types};
use peak_ir::{FunctionId, Op};
use peak_source::{Result, Span};
use peak_syntax::ast::{Expr, ExprKind, FieldValue, Text, TypeNode};

impl<'t> Checker<'t> {
  /// The values of `mock.each([...])`, or none for one fixed response.
  pub(crate) fn each_response(&self, value: &'t Expr) -> Result<Option<&'t Expr>> {
    let ExprKind::Call { left, .. } = &value.kind else {
      return Ok(None);
    };
    let ExprKind::Member { left: owner, name, .. } = &left.kind else {
      return Ok(None);
    };
    let ExprKind::Name { name: owner, .. } = &owner.kind else {
      return Ok(None);
    };
    if &*owner.text != "mock"
      || &*name.text != "each"
      || self.find_local("mock").is_some()
      || self.find_global("mock").is_some()
    {
      return Ok(None);
    }
    only_argument(value).map(Some)
  }

  pub(crate) fn prelude_type(&mut self, name: &str, arguments: &[Type], span: Span) -> Result<Type> {
    let outer = self.module;
    self.module = self.prelude();
    let generic = self.find_generic(name);
    self.module = outer;
    let generic = generic.ok_or_else(|| internal("a type of the prelude is missing"))?;
    self.instantiate_type(generic, arguments, span, false)
  }

  /// Adds the method that records its arguments. Its body is written later.
  pub(crate) fn mock_method(
    &mut self,
    wanted: FunctionId,
    bound: &Bound,
    this: Type,
    span: Span,
  ) -> Result<Type> {
    let declared = &self.interfaces[bound.interface];
    let (module, scope) = (declared.module, declared.scope.clone());
    let arguments = with_self(this, &bound.arguments);
    let found = self.function(wanted);
    let (name, fallible, declared_result) = (found.name.clone(), found.fallible, found.result);
    let (node, declared) = (found.node, found.parameters.clone());
    let node: Node<'t> = node.ok_or_else(|| internal("a method without declaration"))?;
    let count = declared.len();
    let members = self.members(this).len();
    let mut parameters = vec![types::EMPTY; count];
    let first = parameters.first_mut().ok_or_else(|| internal("a method without receiver"))?;
    *first = self.intern_view(this, &vec![false; members], true);
    let mut fields = Vec::with_capacity(count);
    let mut order = Vec::with_capacity(count);
    for (index, (slot, &pattern)) in parameters.iter_mut().zip(&declared).enumerate().skip(1) {
      *slot = self.replace(&scope, &arguments, pattern, span)?;
      let parameter = node.parameters.get(index).ok_or_else(|| internal("a parameter without name"))?;
      insert_field(&mut fields, &mut order, &parameter.name)?;
      let at = order.get(index - 1).copied().ok_or_else(|| internal("a field without place"))?;
      fields.get_mut(at as usize).ok_or_else(|| internal("a field without place"))?.payload = *slot;
    }
    let result = self.replace(&scope, &arguments, declared_result, span)?;
    self.add_function(Function {
      name,
      node: Some(node),
      origin: None,
      scope: Default::default(),
      is_abstract: false,
      module,
      position: 0,
      result,
      owner: this,
      implementation: None,
      defaults: Vec::new(),
      contract: None,
      references: [types::EMPTY; 2],
      writes: vec![false; members],
      writes_in: None,
      fresh_result: false,
      receiver: true,
      restricted: false,
      fallible,
      is_async: false,
      generator: None,
      parameters,
      body: Vec::new(),
      calls: Vec::new(),
      receiver_calls: Vec::new(),
      fresh_calls: Vec::new(),
      converts: false,
      uses_shared: true,
      stores_reference: true,
      needs: None,
      build: Build::Mock,
      is_damaged: false,
      span: node.name.span,
      outer: None,
      first_slot: 0,
    });
    let parts = [self.intern_shape(&fields, false), result];
    let generic = if result == types::VOID { "MockAction" } else { "MockMethod" };
    self.prelude_type(generic, &parts, span)
  }

  pub(crate) fn mock_type(&mut self, bound: &Bound, answered: &[bool], span: Span) -> Result<Type> {
    let found = self.mocks.iter().find(|mock| {
      mock.interface == bound.interface
        && same_types(&mock.arguments, &bound.arguments)
        && mock.answered == answered
    });
    if let Some(found) = found {
      return Ok(found.ty);
    }
    let methods = self.declared_methods(bound.interface);
    let name = format!("mock {}", self.bound_text(bound.interface, &bound.arguments));
    let members = methods
      .iter()
      .zip(answered)
      .filter(|(_, answered)| **answered)
      .map(|(method, _)| Variant {
        name: Some(method.name.text.clone()),
        readonly: true,
        ..Variant::default()
      })
      .collect();
    // A method can receive another mock of this type.
    let record = plain_definition(Some(Text::from(name)), Kind::Record, members);
    let ty = self.register_type(record);
    self.mocks.push(Mock {
      interface: bound.interface,
      arguments: bound.arguments.clone(),
      answered: answered.to_vec(),
      ty,
    });
    self.implementations.push(Implementation {
      item: None,
      target: ty,
      scope: Default::default(),
      interface: Some(bound.interface),
      arguments: bound.arguments.clone(),
      extension: false,
      is_twin: false,
      is_default: false,
      replaces: false,
    });
    let answered = methods.iter().zip(answered).filter(|(_, answered)| **answered);
    for (field, (method, _)) in answered.enumerate() {
      let this = self.interfaces[bound.interface].this;
      let wanted = self.find_function(this, &method.name.text);
      let wanted = wanted.ok_or_else(|| internal("a method that the interface does not have"))?;
      let payload = self.mock_method(wanted, bound, ty, span)?;
      let member = self.definition_mut(ty).members.get_mut(field);
      member.ok_or_else(|| internal("a mock without field"))?.payload = payload;
    }
    Ok(ty)
  }

  /// Creates the record of a method with its responses, which can be absent.
  pub(crate) fn mock_field(&mut self, ty: Type, value: Option<&'t Expr>, span: Span) -> Result<()> {
    // A function computes each response, unless the method returns functions.
    let mut computed = false;
    if let Some(responses) = self.find_member(ty, "responses")
      && value.is_some_and(|value| matches!(value.kind, ExprKind::Lambda(_)))
    {
      let element = self.payload_type(self.payload_type(ty, responses), 0);
      computed = self.kind(element) != Some(Kind::Function);
    }
    let members: Vec<(Option<Text>, Type)> =
      self.members(ty).iter().map(|member| (member.name.clone(), member.payload)).collect();
    for (name, part) in &members {
      let part = *part;
      match (name.as_deref(), value) {
        (Some("used"), _) => {
          self.emit(Op::Integer { number: 0, large: None }, types::INTEGER, span);
        }
        (Some("in_order"), _) => {
          let in_order = match value {
            Some(value) => self.each_response(value)?.is_some(),
            None => false,
          };
          self.emit(Op::Boolean(in_order), types::BOOLEAN, span);
        }
        (Some("compute"), _) => {
          if computed && let Some(value) = value {
            let wanted = self.payload_type(part, SUCCESS_TAG as usize);
            self.expected_expression(value, wanted)?;
          }
          let tag = if computed { SUCCESS_TAG } else { FAILURE_TAG };
          self.emit(Op::Variant(tag), part, span);
        }
        (Some("responses"), Some(value)) if !computed => self.responses(part, value, span)?,
        _ => {
          self.emit(Op::List { count: 0 }, part, span);
        }
      }
    }
    let order = (0..members.len() as u32).collect();
    self.emit(Op::Struct { order }, ty, span);
    Ok(())
  }

  fn responses(&mut self, part: Type, value: &'t Expr, span: Span) -> Result<()> {
    let list = self.each_response(value)?;
    let wanted = if list.is_some() { part } else { self.payload_type(part, 0) };
    let written = list.unwrap_or(value);
    let found = self.expected_expression(written, wanted)?;
    if found != wanted {
      return Err(self.mismatch(written.whole(), "C328", "The response has to be", wanted, found));
    }
    if list.is_none() {
      self.emit(Op::List { count: 1 }, part, span);
    }
    Ok(())
  }

  /// `mock Interface { method: response }`
  pub(crate) fn mock_literal(&mut self, node: &'t Expr) -> Result<Type> {
    let ExprKind::Mock { interface: written, fields } = &node.kind else {
      return Err(internal("not a mock"));
    };
    let written: &'t TypeNode = written;
    let name = &written.name;
    if !self.testing || self.active.is_some() {
      return Err(error(node.start, "C328", "Only the code of a test can use 'mock'"));
    }
    let bound = self.applied_interface(written, types::EMPTY, false)?;
    if bound.arguments.contains(&types::EMPTY) {
      let message = format!("Write every type argument of '{}'", name.text);
      return Err(error(name.span, "C328", message));
    }
    let (values, answered) = self.mock_responses(&bound, name, fields)?;
    let ty = self.mock_type(&bound, &answered, name.span)?;
    let scope = self.interfaces[bound.interface].scope.clone();
    let arguments = with_self(ty, &bound.arguments);
    self.require_bounds(&scope, &arguments, 1, name.span)?;
    let count = self.members(ty).len();
    let mut order = Vec::with_capacity(count);
    // Evaluate the responses in the order of the code.
    for field in fields {
      self.answer(ty, &field.name.text, Some(&field.value), node.start, &mut order)?;
    }
    let methods = self.declared_methods(bound.interface);
    for ((method, answered), value) in methods.iter().zip(answered).zip(values) {
      if answered && !value {
        self.answer(ty, &method.name.text, None, node.start, &mut order)?;
      }
    }
    self.emit(Op::Struct { order }, ty, node.start);
    Ok(ty)
  }

  fn answer(
    &mut self,
    ty: Type,
    name: &str,
    value: Option<&'t Expr>,
    span: Span,
    order: &mut Vec<u32>,
  ) -> Result<()> {
    let index = self.find_member(ty, name).ok_or_else(|| internal("a mock without field"))?;
    order.push(index as u32);
    let field = self.payload_type(ty, index);
    if field < types::FIRST_ENUM {
      // The declaration of the method failed.
      return Err(consequence());
    }
    self.mock_field(field, value, span)
  }

  /// Which methods have a response in the code, and which the mock answers.
  fn mock_responses(
    &mut self,
    bound: &Bound,
    name: &peak_syntax::ast::Name,
    fields: &'t [FieldValue],
  ) -> Result<(Vec<bool>, Vec<bool>)> {
    let methods = self.declared_methods(bound.interface);
    let mut values = vec![false; methods.len()];
    let mut answered = Vec::with_capacity(methods.len());
    for method in methods {
      answered.push(method.is_required);
      if method.is_required && (method.is_static || !method.generics.is_empty()) {
        let kind = if method.is_static { "static" } else { "generic" };
        let message = format!("A mock cannot have the {kind} method '{}'", method.name.text);
        return Err(error(name.span, "C328", message));
      }
    }
    for field in fields {
      let field = &field.name;
      let found = methods.iter().enumerate().find(|(_, method)| method.name.text == field.text);
      let Some((index, method)) = found else {
        let message = format!("'{}' has no method '{}'", name.text, field.text);
        return Err(error(field.span, "C328", message));
      };
      let (Some(value), Some(answered)) = (values.get_mut(index), answered.get_mut(index)) else {
        return Err(internal("a method without place"));
      };
      if *value {
        let message = format!("Duplicate response for '{}'", field.text);
        return Err(error(field.span, "C328", message));
      }
      if method.is_static || !method.generics.is_empty() {
        let kind = if method.is_static { "static" } else { "generic" };
        let message = format!("A mock cannot answer the {kind} method '{}'", field.text);
        return Err(error(field.span, "C328", message));
      }
      let this = self.interfaces[bound.interface].this;
      let declared = self.find_function(this, &field.text);
      let declared = declared.ok_or_else(|| internal("a method that the interface does not have"))?;
      self.note_function(field, declared);
      if self.function(declared).result == types::VOID {
        let message = format!("'{}' returns nothing, so it needs no response", field.text);
        return Err(error(field.span, "C328", message));
      }
      *value = true;
      *answered = true;
    }
    Ok((values, answered))
  }
}
