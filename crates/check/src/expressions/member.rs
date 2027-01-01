//! What follows a value: a field, a method, a position or a call.

use crate::base::{error, internal};
use crate::calls::arguments::{call_arguments, only_argument, unexpected_argument};
use crate::calls::overload::Choice;
use crate::expressions::expression::{ChainKind, require, upcoming};
use crate::functions::lookup::Method;
use crate::notes::Meaning;
use crate::recovery::consequence;
use crate::state::{Chain, Checker, Kind};
use crate::statements::blocks::BodyRef;
use peak_bytecode::program::{SUCCESS_TAG, Type, types};
use peak_bytecode::text::{TEXT_METHODS, TextMethod, Wrapper};
use peak_ir::Op;
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Expr, ExprKind, Name};

impl<'t> Checker<'t> {
  pub(crate) fn text_member(&mut self, name: &Name, chain: &mut Chain<'t>) -> Result<Type> {
    let Some((index, method)) = text_method(&name.text) else {
      let hint = crate::suggest::did_you_mean(&name.text, TEXT_METHODS.iter().map(|method| method.name));
      let unseen = self.unseen_method(types::TEXT, &name.text);
      let message = unseen.unwrap_or_else(|| format!("Unknown method '{}' of string{hint}", name.text));
      return Err(error(name.span, "C256", message));
    };
    self.note_text_method(name, method);
    if !method.property {
      let call = require(chain, ChainKind::Call, name.after, '(')?;
      let arguments = call_arguments(call);
      for (position, parameter) in method.parameters.iter().enumerate() {
        let Some(argument) = arguments.get(position) else {
          return Err(error(call.close, "C104", "Expected an expression"));
        };
        if self.expected_expression(argument, *parameter)? != *parameter {
          let message = format!("Wrong type for argument {} of '{}'", position + 1, name.text);
          return Err(error(argument.after, "C210", message));
        }
      }
      if arguments.len() > method.parameters.len() {
        let span = unexpected_argument(call, method.parameters.len());
        return Err(error(span, "C100", "Expected ')'"));
      }
    }
    let result = match method.wrapper {
      Wrapper::Optional => self.standard_enum(Kind::Option, method.result, types::EMPTY, name.after)?,
      Wrapper::Listed => self.list_type(method.result, 0),
      Wrapper::Plain => method.result,
    };
    self.emit(Op::TextMethod(index as u32), result, name.span);
    self.origin = 0;
    Ok(result)
  }

  pub(crate) fn note_text_method(&self, name: &Name, method: &TextMethod) {
    let meaning = if method.property { Meaning::Field } else { Meaning::Method };
    self.note_given(name, "string", meaning, || {
      let parameters: Vec<_> = method.parameters.iter().map(|&ty| self.type_text(ty)).collect();
      let result = self.type_text(method.result);
      let result = match method.wrapper {
        Wrapper::Optional => format!("Option<{result}>"),
        Wrapper::Listed => format!("{result}[]"),
        Wrapper::Plain => result,
      };
      match method.property {
        true => result,
        false => format!("({}) -> {result}", parameters.join(", ")),
      }
    });
  }

  pub(crate) fn index_operand(&mut self, node: &'t Expr) -> Result<()> {
    let position = index_position(node)?;
    if self.expected_expression(position, types::INTEGER)? != types::INTEGER {
      return Err(error(position.after, "C303", "Expected an int position"));
    }
    Ok(())
  }

  /// A literal position in an array is checked now and always has a value.
  pub(crate) fn known_position(&self, ty: Type, node: &'t Expr) -> Result<bool> {
    let position = index_position(node)?;
    let (Some(Kind::Array { length }), ExprKind::Integer { number, negative }) =
      (self.kind(ty), &position.kind)
    else {
      return Ok(false);
    };
    if *negative || *number >= u64::from(length) {
      let message = format!("This array has the positions 0 to {}", length.wrapping_sub(1));
      return Err(error(position.start, "C304", message));
    }
    Ok(true)
  }

  pub(crate) fn key_method(
    &mut self,
    ty: Type,
    choices: &[Choice],
    node: &'t Expr,
    key: &mut Type,
  ) -> Result<(Method, usize)> {
    let value = index_position(node)?;
    self.escape(self.origin);
    let hint = match choices {
      [only] => only.arguments.first().copied().unwrap_or(types::EMPTY),
      _ => types::EMPTY,
    };
    *key = self.expected_expression(value, hint)?;
    let chosen = self.choose(choices, *key, self.literal);
    let Some(choice) = choices.get(chosen) else {
      let (owner, found) = (self.type_text(ty), self.type_text(*key));
      let (owner, found) = (clip(&owner, 90), clip(&found, 90));
      let message = format!("'{owner}' has no positions of type '{found}'");
      return Err(error(value.start, "C303", message));
    };
    let wanted = *choice.arguments.first().ok_or_else(|| internal("an Index without its key type"))?;
    let adapted = self.adapt(*key, self.literal, wanted)?;
    *key = self.as_expected(adapted, wanted, value.after)?;
    Ok((choice.method.clone(), chosen))
  }

  pub(crate) fn index_value(&mut self, ty: Type, node: &'t Expr) -> Result<Type> {
    let choices = self.operator_methods(ty, "Index")?;
    if !choices.is_empty() {
      let mut key = types::EMPTY;
      let (method, _) = self.key_method(ty, &choices, node, &mut key)?;
      return self.call_method(method, ty, node.mark);
    }
    if self.is_named(ty) {
      let name = self.type_text(ty);
      let name = clip(&name, 150);
      let message = format!("Implement 'Index' for '{name}' to read its positions");
      return Err(error(node.mark, "C303", message));
    }
    if ty == types::TEXT {
      return Err(error(node.mark, "C303", "Strings have no positions. Use slice or chars()"));
    }
    if !self.is_list(ty) {
      return Err(error(node.mark, "C303", "Expected a list or an array before the position"));
    }
    self.index_operand(node)?;
    self.origin = 0;
    let element = self.payload_type(ty, 0);
    if self.known_position(ty, node)? {
      self.emit(Op::IndexArray, element, node.mark);
      return Ok(element);
    }
    let result = self.standard_enum(Kind::Option, element, types::EMPTY, node.after)?;
    self.emit(Op::Index, result, node.mark);
    Ok(result)
  }

  pub(crate) fn is_mock(&self, ty: Type) -> bool {
    let layout = self.layout(ty);
    self.mocks.iter().any(|mock| mock.ty == layout)
  }

  pub(crate) fn member(&mut self, ty: Type, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    let ExprKind::Member { name, .. } = &node.kind else {
      return Err(internal("not a member"));
    };
    if self.at_cursor(name) {
      self.offer_members(ty)?;
      return Err(consequence());
    }
    if self.is_mock(ty)
      && !self.inside_impl(ty)
      && self.find_member(ty, &name.text).is_none()
      && upcoming(chain, ChainKind::Call).is_none()
      && self.find_method(self.layout(ty), &name.text)?.is_some()
    {
      let text = &name.text;
      let message =
        format!("'{text}' has its own code in the interface, so the mock does not record its calls");
      return Err(error(name.span, "C328", message));
    }
    self.require_declared(&name.text)?;
    let called = self.builtin_method(ty, node, chain)?;
    if called != types::EMPTY {
      return Ok(called);
    }
    let position = is_position(name);
    if position && !self.is_tuple(ty) {
      return Err(error(name.span, "C270", "Expected a tuple before the position"));
    }
    if self.is_tuple(ty) && (!position || self.find_member(ty, &name.text).is_none()) {
      let last = self.members(ty).len().wrapping_sub(1);
      let message = format!("This tuple has the positions .0 to .{last}");
      return Err(error(name.span, "C251", message));
    }
    if self.is_list(ty) {
      return self.list_member(ty, node, chain);
    }
    if !self.is_struct(ty)
      && (ty != types::TEXT || text_method(&name.text).is_none())
      && self.find_method(ty, &name.text)?.is_some()
    {
      return self.method_call(ty, false, node, true, chain);
    }
    if ty == types::TEXT {
      return self.text_member(name, chain);
    }
    if self.kind(ty) == Some(Kind::Parameter) {
      if self.parameter_bounds(ty).is_some_and(|id| !self.bound_lists[id].is_empty()) {
        return self.method_call(ty, false, node, true, chain);
      }
      self.reject_parameter(ty, "use its members", name.span)?;
    }
    if self.kind(ty) == Some(Kind::Task) {
      return self.task_member(ty, name, chain);
    }
    if self.is_struct(ty) {
      return self.struct_member(ty, node, name, chain);
    }
    self.other_member(ty, node, name, chain)
  }

  fn struct_member(
    &mut self,
    ty: Type,
    node: &'t Expr,
    name: &'t Name,
    chain: &mut Chain<'t>,
  ) -> Result<Type> {
    let stored = self.find_member(ty, &name.text);
    let function_field =
      stored.is_some_and(|index| self.kind(self.payload_type(ty, index)) == Some(Kind::Function));
    if self.definition(ty).name.is_some() && !function_field {
      // Outside its methods, a name of a mock without a call is the record of
      // the calls.
      let method = upcoming(chain, ChainKind::Call).is_some()
        || ((self.find_member(ty, &name.text).is_none() || self.inside_impl(ty))
          && self.find_method(self.layout(ty), &name.text)?.is_some());
      if method {
        return self.method_call(ty, false, node, true, chain);
      }
    }
    let index = self.member_index(ty, name)?;
    let field = self.payload_type(ty, index);
    self.emit(Op::Field(index as u32), field, name.span);
    self.origin = 0;
    Ok(field)
  }

  /// `or_else` of an Option or a Result. Other types have no members here.
  fn other_member(
    &mut self,
    ty: Type,
    node: &'t Expr,
    name: &'t Name,
    chain: &mut Chain<'t>,
  ) -> Result<Type> {
    let or_else = self.is_failure(ty) && &*name.text == "or_else";
    if ty != types::VOID && !or_else && upcoming(chain, ChainKind::Call).is_some() {
      let owner = self.type_text(ty);
      let unseen = self.unseen_method(self.layout(ty), &name.text);
      let message = unseen.unwrap_or_else(|| format!("Unknown method '{}' of '{owner}'", name.text));
      return Err(error(name.span, "C256", message));
    }
    if !or_else {
      return Err(error(name.span, "C270", "Expected a struct before the field"));
    }
    self.note_or_else(name, ty);
    // The argument is evaluated only on failure, which a function cannot do.
    let call = require(chain, ChainKind::Call, name.after, '(')?;
    let argument = only_argument(call)?;
    let success = self.payload_type(ty, SUCCESS_TAG as usize);
    if matches!(argument.kind, ExprKind::Lambda(_)) && self.kind(success) != Some(Kind::Function) {
      let message = match self.kind(ty) {
        Some(Kind::Result) => {
          "or_else takes a value, as in or_else(0). To use the error, write 'catch e { ... }'"
        }
        _ => "or_else takes a value, as in or_else(0). It is only calculated when it is needed",
      };
      return Err(error(argument.start, "C209", message));
    }
    let body = BodyRef { statements: &[], value: Some(argument), close: Span::default(), lambda: false };
    let result = self.recover(ty, node.mark, body, None)?;
    self.origin = 0;
    Ok(result)
  }

  pub(crate) fn note_or_else(&self, name: &Name, ty: Type) {
    self.note_given(name, "failure", Meaning::Method, || {
      let value = self.type_text(self.payload_type(ty, SUCCESS_TAG as usize));
      format!("({value}) -> {value}")
    });
  }

  /// Calls the function below the arguments on the stack. Nobody knows which
  /// one it is, so it can do anything with them.
  pub(crate) fn call_value(&mut self, ty: Type, node: &'t Expr) -> Result<Type> {
    let parts: Vec<Type> = self.members(ty).iter().map(|member| member.payload).collect();
    let Some((&result, takes)) = parts.split_last() else {
      return Err(internal("a function type without result"));
    };
    let arguments = call_arguments(node);
    let count = takes.len();
    self.escape(self.origin);
    for (index, &wanted) in takes.iter().enumerate() {
      let Some(argument) = arguments.get(index) else {
        let (code, message) =
          if index > 0 { ("C100", "Expected ','") } else { ("C104", "Expected an expression") };
        return Err(error(node.close, code, message));
      };
      if self.expected_expression(argument, wanted)? != wanted {
        let text = self.type_text(wanted);
        let text = clip(&text, 150);
        let message = format!("Wrong type for argument {}. Expected '{text}'", index + 1);
        return Err(error(argument.after, "C210", message));
      }
    }
    if arguments.len() > count {
      return Err(error(unexpected_argument(node, count), "C100", "Expected ')'"));
    }
    if let Some(function) = self.active_mut() {
      function.uses_shared = true;
      function.stores_reference = true;
    }
    self.emit(Op::CallReference { arguments: count as u32 }, result, node.mark);
    self.origin = 0;
    Ok(result)
  }
}

fn index_position(node: &Expr) -> Result<&Expr> {
  match &node.kind {
    ExprKind::Index { index, .. } => Ok(index),
    _ => Err(internal("not a position")),
  }
}

/// A position of a tuple, such as `.0`.
pub(crate) fn is_position(name: &Name) -> bool {
  name.text.starts_with(|first: char| first.is_ascii_digit())
}

pub(crate) fn text_method(name: &str) -> Option<(usize, &'static TextMethod)> {
  static METHODS: [TextMethod; TEXT_METHODS.len()] = TEXT_METHODS;
  METHODS.iter().enumerate().find(|(_, method)| method.name == name)
}
