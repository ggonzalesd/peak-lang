//! Methods of lists and arrays.

use crate::base::{error, internal};
use crate::calls::arguments::{call_arguments, unexpected_argument};
use crate::expressions::expression::{ChainKind, require};
use crate::functions::lookup::Method;
use crate::notes::Meaning;
use crate::records::{CHANGES, COPIES};
use crate::state::{Chain, Checker, Kind};
use crate::suggest::similar_to;
use peak_bytecode::list::{ElementRule, LIST_METHODS, ListMethod, valid_element};
use peak_bytecode::number::is_number;
use peak_bytecode::program::{Type, types};
use peak_ir::Op;
use peak_source::Result;
use peak_syntax::ast::{Expr, ExprKind, Name, TypeNode};

/// The methods that take a function, `enumerate` and `sum`.
pub(crate) const LIST_FUNCTIONS: [&str; 10] =
  ["map", "filter", "find", "any", "all", "reduce", "sort_by", "sort_with", "enumerate", "sum"];

impl<'t> Checker<'t> {
  /// The methods that take a function are generic functions of the prelude.
  /// Their first two types are the list and its element. `EMPTY` if the method
  /// is not one of `LIST_FUNCTIONS`.
  pub(crate) fn list_function(&mut self, ty: Type, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    let (name, written) = member_parts(node)?;
    if !is_list_function(&name.text) {
      return Ok(types::EMPTY);
    }
    let element = self.payload_type(ty, 0);
    if &*name.text == "sum" && !is_number(element) {
      let message = format!("'sum' needs numbers, and the elements are {}", self.type_text(element));
      return Err(error(name.span, "C302", message));
    }
    let known = vec![self.layout(ty), element];
    let function = self.find_prelude(&name.text).ok_or_else(|| internal("a list function is missing"))?;
    self.note_function(name, function);
    let call = require(chain, ChainKind::Call, name.after, '(')?;
    let result = self.generic_call(Method { function, known }, call, ty, true, written, types::EMPTY)?;
    if &*name.text == "map" && self.payload_type(result, 0) == types::VOID && !self.in_version() {
      self.empty_lists.push(name.span);
    }
    Ok(result)
  }

  pub(crate) fn list_member(&mut self, ty: Type, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    let (name, _) = member_parts(node)?;
    if COPIES.contains(&&*name.text) {
      return self.copied_value(ty, name, chain);
    }
    if CHANGES.contains(&&*name.text) {
      self.write_list(ty, &name.text, name.span)?;
      self.reject_copy(node, name.span)?;
    }
    let result = self.list_function(ty, node, chain)?;
    if result != types::EMPTY {
      return Ok(result);
    }
    let element = self.payload_type(ty, 0);
    let array = matches!(self.kind(ty), Some(Kind::Array { .. }));
    static METHODS: [ListMethod; LIST_METHODS.len()] = LIST_METHODS;
    let Some((index, method)) = METHODS.iter().enumerate().find(|(_, method)| method.name == &*name.text)
    else {
      if self.find_method(self.method_owner(ty), &name.text)?.is_some() {
        return self.method_call(ty, false, node, true, chain);
      }
      if let Some(problem) = self.changing_method(ty, name)? {
        return Err(problem);
      }
      let owner = match (array, self.is_readonly_list(ty)) {
        (_, true) => "a readonly list",
        (true, _) => "an array",
        _ => "a list",
      };
      let hint =
        similar_to(&name.text, METHODS.iter().map(|method| method.name).chain(LIST_FUNCTIONS).chain(COPIES));
      let unseen = self.unseen_method(self.method_owner(ty), &name.text);
      let message = unseen.unwrap_or_else(|| format!("Unknown method '{}' of {owner}{hint}", name.text));
      return Err(error(name.span, "C256", message));
    };
    if array && method.resizes {
      let message = format!("An array cannot change its size. Use a list for '{}'", name.text);
      return Err(error(name.span, "C301", message));
    }
    // The VM knows the basic types. The prelude has the methods for the others.
    let written = !valid_element(method.rule, element);
    if written {
      self.require_element(method.rule, element, name)?;
    }
    if self.notes.is_some() {
      // Before the arguments, which can have errors.
      let result = self.list_result(method.result, ty, element, name)?;
      self.note_list_method(method, element, result, name);
    }
    if !method.property {
      self.list_arguments(method, element, name, chain)?;
    }
    let result = self.list_result(method.result, ty, element, name)?;
    if written {
      let types = [self.layout(ty), self.layout(element)];
      return self.call_prelude(&name.text, &types, name.span);
    }
    let list = self.layout(element);
    self.emit(Op::ListMethod { method: index as u32, list }, result, name.span);
    self.origin = 0;
    Ok(result)
  }

  pub(crate) fn require_element(&mut self, rule: ElementRule, element: Type, name: &Name) -> Result<()> {
    let found = match rule {
      ElementRule::Equal => element != types::VOID && self.is_comparable(element)?,
      ElementRule::Ordered => self.written_implementation(element, "Ordered")?.is_some(),
      _ => false,
    };
    if found {
      return Ok(());
    }
    let wanted = match rule {
      ElementRule::Any => "",
      ElementRule::Equal => "elements that implement 'Equal'",
      ElementRule::Ordered => "elements that implement 'Ordered'",
      ElementRule::Text => "elements of type char or string",
    };
    Err(error(name.span, "C302", format!("'{}' needs {wanted}", name.text)))
  }

  fn list_arguments(
    &mut self,
    method: &ListMethod,
    element: Type,
    name: &Name,
    chain: &mut Chain<'t>,
  ) -> Result<()> {
    let call = require(chain, ChainKind::Call, name.after, '(')?;
    let arguments = call_arguments(call);
    let count = method.parameters.len();
    for (position, kind) in method.parameters.chars().enumerate() {
      let Some(argument) = arguments.get(position) else {
        return Err(error(call.close, "C104", "Missing argument"));
      };
      let expected = match kind {
        'i' => types::INTEGER,
        'e' => element,
        't' => types::TEXT,
        _ => self.list_type(element, 0),
      };
      let actual = self.expected_expression(argument, expected)?;
      let valid = actual == expected
        || (kind == 'l' && self.is_list(actual) && self.payload_type(actual, 0) == element);
      if !valid {
        return Err(self.wrong_argument(argument, (position + 1, None), &name.text, (expected, actual)));
      }
      if kind != 'i'
        && kind != 't'
        && element >= types::FIRST_ENUM
        && let Some(function) = self.active_mut()
      {
        function.stores_reference = true;
      }
    }
    if arguments.len() > count {
      return Err(error(unexpected_argument(call, count), "C100", "Too many arguments"));
    }
    Ok(())
  }

  pub(crate) fn note_list_method(&self, method: &ListMethod, element: Type, result: Type, name: &Name) {
    let meaning = if method.property { Meaning::Field } else { Meaning::Method };
    self.note_given(name, "list", meaning, || {
      let element = self.type_text(element);
      let parameters = method.parameters.chars().map(|kind| match kind {
        'i' => "int".to_owned(),
        't' => "string".to_owned(),
        'e' => element.clone(),
        _ => format!("{element}[]"),
      });
      let (parameters, result) = (parameters.collect::<Vec<_>>().join(", "), self.type_text(result));
      if method.property { result } else { format!("({parameters}) -> {result}") }
    });
  }

  /// The type for the result letter of a method.
  pub(crate) fn list_result(&mut self, letter: char, list: Type, element: Type, name: &Name) -> Result<Type> {
    let payload = match letter {
      'v' => return Ok(types::VOID),
      'i' => return Ok(types::INTEGER),
      'b' => return Ok(types::BOOLEAN),
      't' => return Ok(types::TEXT),
      's' => return Ok(list),
      'e' => element,
      'n' => types::INTEGER,
      'l' => self.list_type(element, 0),
      _ => {
        return self.standard_enum(Kind::Result, types::VOID, crate::types::INDEX_ERROR, name.after);
      }
    };
    self.standard_enum(Kind::Option, payload, types::EMPTY, name.after)
  }
}

pub(crate) fn member_parts(node: &Expr) -> Result<(&Name, Option<&TypeNode>)> {
  match &node.kind {
    ExprKind::Member { name, ty, .. } => Ok((name, ty.as_deref())),
    _ => Err(internal("not a member")),
  }
}

pub(crate) fn is_list_function(name: &str) -> bool {
  LIST_FUNCTIONS.contains(&name)
}

pub(crate) fn is_list_method(name: &str) -> bool {
  LIST_METHODS.iter().any(|method| method.name == name) || is_list_function(name) || COPIES.contains(&name)
}
