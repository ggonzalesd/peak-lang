//! Methods of operators and methods that several impls give.

use crate::base::{error, internal};
use crate::calls::arguments::call_arguments;
use crate::functions::lookup::Method;
use crate::generics::scope::with_self;
use crate::interfaces::implementations::Found;
use crate::state::{Checker, InterfaceId, Kind, Literal};
use peak_bytecode::number;
use peak_bytecode::program::{Type, types};
use peak_source::Result;
use peak_syntax::ast::{Expr, Item};

/// A method that an operator or a name can mean, with the arguments of its
/// interface.
#[derive(Clone, Debug)]
pub(crate) struct Choice {
  pub method: Method,
  pub arguments: Vec<Type>,
}

impl<'t> Checker<'t> {
  /// The impl of a mock has no item, like a function without an impl.
  fn impl_item(&self, implementation: Option<usize>) -> Option<&'t Item> {
    implementation.and_then(|id| self.implementations[id].item)
  }

  pub(crate) fn add_choice(
    &mut self,
    choices: &mut Vec<Choice>,
    ty: Type,
    interface: InterfaceId,
    found: &Found,
    name: &str,
  ) -> Result<()> {
    let mut method = None;
    if let Some(implementation) = found.implementation {
      let item = self.impl_item(Some(implementation)).map(std::ptr::from_ref);
      let written = self.functions_named(name).iter().copied().rfind(|&id| {
        let function = self.function(id);
        self.impl_item(function.implementation).map(std::ptr::from_ref) == item
          && (item.is_none() || function.implementation == Some(implementation))
          && function.origin.is_none()
      });
      method = written.map(|function| Method { function, known: found.known.clone() });
    }
    let method = match method {
      Some(method) => method,
      None => {
        let this = self.interfaces[interface].this;
        let function = self.find_function(this, name);
        let function = function.ok_or_else(|| internal("a method that the interface does not have"))?;
        Method { function, known: with_self(ty, &found.arguments) }
      }
    };
    choices.push(Choice { method, arguments: found.arguments.clone() });
    Ok(())
  }

  /// The impls of a standard interface that a program wrote for the type.
  pub(crate) fn operator_methods(&mut self, ty: Type, name: &str) -> Result<Vec<Choice>> {
    let ty = self.method_owner(ty);
    let mut result = Vec::new();
    if ty == types::EMPTY {
      return Ok(result);
    }
    let prelude = self.prelude();
    let interface =
      self.interface_in(prelude, name).ok_or_else(|| internal("a standard interface is missing"))?;
    let methods = self.declared_methods(interface);
    // From one, it skips the operators that the type has in the language.
    let mut position = usize::from(self.kind(ty) != Some(Kind::Parameter));
    while let Some(found) = self.next_implementation(ty, interface, true, &mut position)? {
      let method = methods.first().ok_or_else(|| internal("an operator without method"))?;
      self.add_choice(&mut result, ty, interface, &found, &method.name.text)?;
    }
    Ok(result)
  }

  /// Several impls of one interface can give a type the same method.
  pub(crate) fn named_methods(&mut self, ty: Type, name: &str) -> Result<Vec<Choice>> {
    let mut result = Vec::new();
    for interface in 0..self.interfaces.len() {
      let this = self.interfaces[interface].this;
      if self.find_function(this, name).is_none() {
        continue;
      }
      let mut position = 0;
      while let Some(found) = self.next_implementation(ty, interface, false, &mut position)? {
        if found.implementation.is_some() || self.kind(ty) == Some(Kind::Parameter) {
          self.add_choice(&mut result, ty, interface, &found, name)?;
          continue;
        }
        let known = with_self(ty, &[]);
        if let Some(function) = self.find_prelude(name) {
          let method = Method { function, known };
          result.push(Choice { method, arguments: found.arguments });
        }
      }
    }
    Ok(result)
  }

  /// A literal number can become the type that an impl needs.
  pub(crate) fn accepts(&self, wanted: Type, actual: Type, source: Literal, adapted: bool) -> bool {
    if self.layout(wanted) == self.layout(actual) {
      return true;
    }
    adapted
      && source.constant
      && number::is_number(wanted)
      && (!number::is_integer(wanted) || !number::is_float(actual))
  }

  /// The number of choices if none takes the value.
  pub(crate) fn choose(&self, choices: &[Choice], actual: Type, source: Literal) -> usize {
    for adapted in [false, true] {
      let found = choices.iter().position(|choice| {
        choice.arguments.first().is_some_and(|&wanted| self.accepts(wanted, actual, source, adapted))
      });
      if let Some(found) = found {
        return found;
      }
    }
    choices.len()
  }

  pub(crate) fn overloaded_call(
    &mut self,
    choices: &[Choice],
    node: &'t Expr,
    receiver: Type,
    bound: bool,
  ) -> Result<Type> {
    let arguments = call_arguments(node);
    let first = usize::from(bound);
    if bound {
      self.escape(self.origin);
    }
    let mut values = Vec::with_capacity(arguments.len());
    for argument in arguments {
      let actual = self.expected_expression(argument, types::EMPTY)?;
      values.push((actual, self.literal));
    }
    for adapted in [false, true] {
      for choice in choices {
        let Some(wanted) = self.takes(&choice.method, &values, first, adapted, node)? else {
          continue;
        };
        for ((argument, &(actual, source)), wanted) in arguments.iter().zip(&values).zip(wanted) {
          let value = self.adapt(actual, source, wanted)?;
          self.as_expected(value, wanted, argument.whole())?;
        }
        let has_receiver = self.function(choice.method.function).receiver;
        let receiver = if bound && has_receiver { receiver } else { types::EMPTY };
        return self.call_method(choice.method.clone(), receiver, node.start);
      }
    }
    let first = choices.first().ok_or_else(|| internal("no method to choose"))?;
    let name = &self.function(first.method.function).name;
    Err(error(node.mark, "C210", format!("No '{name}' takes these arguments")))
  }

  /// The types that the method wants, if it takes the values.
  fn takes(
    &mut self,
    method: &Method,
    values: &[(Type, Literal)],
    first: usize,
    adapted: bool,
    node: &'t Expr,
  ) -> Result<Option<Vec<Type>>> {
    let function = self.function(method.function);
    if function.scope.len() > method.known.len() || function.parameters.len() != values.len() + first {
      return Ok(None);
    }
    let (scope, parameters) = (function.scope.clone(), function.parameters.clone());
    let mut wanted = Vec::with_capacity(values.len());
    for (&parameter, &(actual, source)) in parameters.iter().skip(first).zip(values) {
      let mut ty = self.layout(parameter);
      if !method.known.is_empty() {
        ty = self.replace(&scope, &method.known, ty, node.start)?;
      }
      if !self.accepts(ty, actual, source, adapted) {
        return Ok(None);
      }
      wanted.push(ty);
    }
    Ok(Some(wanted))
  }
}
