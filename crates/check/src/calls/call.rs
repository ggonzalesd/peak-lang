//! Calls of functions that are known.

use crate::base::{error, internal};
use crate::calls::arguments::{argument_value, call_arguments};
use crate::functions::lookup::Method;
use crate::generics::infer::start_inference;
use crate::state::{Checker, GroupId, Literal};
use peak_bytecode::program::{Type, types};
use peak_ir::{FunctionId, Op};
use peak_source::{Diagnostic, Result, Span, clip};
use peak_syntax::ast::{Expr, TypeNode};

impl<'t> Checker<'t> {
  pub(crate) fn lend(&mut self, group: GroupId, borrows: bool, function: FunctionId) {
    if !borrows {
      self.escape(group);
    } else if group != 0 {
      self.groups[group].loans.push(function);
    }
  }

  pub(crate) fn closure(&mut self, ty: Type, function: FunctionId, span: Span) -> Type {
    self.emit(Op::Closure(function), ty, span);
    self.origin = 0;
    ty
  }

  /// A method reference as a value that can be stored anywhere.
  pub(crate) fn method_value(&mut self, ty: Type, span: Span) -> Result<Type> {
    let (function, bound) = self.method_of(ty).ok_or_else(|| internal("not a reference to a method"))?;
    if !bound {
      self.emit(Op::Drop, types::EMPTY, span);
    }
    self.escape(self.origin);
    let signature = self.signature_type(function, bound);
    Ok(self.closure(signature, function, span))
  }

  /// The receiver of a bound call is already on the stack. Unknown types come
  /// from the owner of a method, the context and the arguments.
  pub(crate) fn generic_call(
    &mut self,
    method: Method,
    node: &'t Expr,
    receiver: Type,
    bound: bool,
    types_node: Option<&'t TypeNode>,
    hint: Type,
  ) -> Result<Type> {
    let generic = method.function;
    let function = self.function(generic);
    let (scope, result, name) = (function.scope.clone(), function.result, function.name.clone());
    let parameters = function.parameters.clone();
    let mut inference = start_inference(scope);
    for (slot, &known) in inference.types.iter_mut().zip(&method.known) {
      *slot = known;
    }
    self.explicit_types(&mut inference, types_node, method.known.len())?;
    if hint != types::EMPTY {
      // A decorator has to give what its recipe reads, and not what its
      // arguments say.
      self.infer(&mut inference, result, hint, !name.starts_with('@'));
    }
    if bound {
      self.escape(self.origin);
    }
    let first = usize::from(bound);
    let arguments = call_arguments(node);
    let targets = self.match_arguments(generic, node, first, false)?;
    let mut values = Vec::with_capacity(arguments.len());
    for (argument, &target) in arguments.iter().zip(&targets) {
      let mut pattern = *parameters.get(target).ok_or_else(|| internal("a parameter without type"))?;
      if target == 0 && self.method_owner(pattern) != pattern && !self.is_readonly_function(pattern) {
        pattern = self.layout(pattern);
      }
      let known = match self.converts_argument(generic, target) {
        true => self.substitute(&inference, pattern, argument.start)?,
        false => types::EMPTY,
      };
      if known != types::EMPTY {
        let (actual, group) = self.converted_argument(argument, known)?;
        values.push((actual, Literal::default()));
        self.escape(group);
        continue;
      }
      let (actual, group) = self.inferred_value(&mut inference, argument_value(argument), pattern)?;
      values.push((actual, self.literal));
      self.escape(group);
    }
    self.require_inferred(&mut inference, &name, node.start)?;
    let version = self.instantiate_function(generic, &inference.types, node.start)?;
    for (position, ((argument, &target), (actual, source))) in
      arguments.iter().zip(&targets).zip(values).enumerate()
    {
      self.typed_argument(version, argument, position, target, actual, source)?;
    }
    self.complete_arguments(version, node, first, &targets)?;
    if bound {
      self.check_receiver(receiver, version, node.start)?;
    }
    self.use_function(version, node.start);
    let result = self.function(version).result;
    self.emit(Op::Call(version), result, node.mark);
    self.result_group(version);
    Ok(result)
  }

  fn wrong_parameter(
    &self,
    argument: &Expr,
    (position, target): (usize, usize),
    function: FunctionId,
    types: (Type, Type),
  ) -> Box<Diagnostic> {
    let called = self.function(function);
    let parameter = called.node.and_then(|node| node.parameters.get(target)).map(|known| &*known.name.text);
    self.wrong_argument(argument, (position + 1, parameter), &called.name, types)
  }

  fn converts_argument(&self, function: FunctionId, target: usize) -> bool {
    let node = self.function(function).node;
    node.and_then(|node| node.parameters.get(target)).is_some_and(|parameter| parameter.converts)
  }

  fn typed_argument(
    &mut self,
    function: FunctionId,
    argument: &Expr,
    position: usize,
    target: usize,
    actual: Type,
    source: Literal,
  ) -> Result<()> {
    let callee = self.function(function);
    let wanted = *callee.parameters.get(target).ok_or_else(|| internal("a parameter without type"))?;
    let (receiver, owner) = (target == 0 && callee.receiver, callee.owner);
    let actual = self.adapt(actual, source, wanted)?;
    if receiver && self.layout(actual) == owner {
      return self.check_receiver(actual, function, argument.whole());
    }
    if self.as_expected(actual, wanted, argument.whole())? != wanted {
      let name = self.function(function).name.clone();
      if name.starts_with('@') {
        let (wanted, found) = (self.type_text(wanted), self.type_text(actual));
        let message =
          format!("'{name}' needs a '{}' here, not a '{}'", clip(&wanted, 100), clip(&found, 100));
        return Err(error(argument.start, "C210", message));
      }
      return Err(self.wrong_parameter(argument, (position, target), function, (wanted, actual)));
    }
    Ok(())
  }

  /// A struct that a function returns is a new record.
  fn result_group(&mut self, function: FunctionId) {
    let callee = self.function(function);
    let (result, fallible) = (callee.result, callee.fallible);
    self.origin = if self.is_struct(result) && !fallible { self.new_group(Some(function)) } else { 0 };
  }

  /// An indirect call goes through a reference to a method.
  pub(crate) fn call_function(
    &mut self,
    function: FunctionId,
    node: &'t Expr,
    bound: bool,
    indirect: bool,
  ) -> Result<Type> {
    let receiver_group = if bound { self.origin } else { 0 };
    // A bound call already has its receiver on the stack.
    let first = usize::from(bound);
    let callee = self.function(function);
    let (parameters, result) = (callee.parameters.clone(), callee.result);
    let (has_receiver, owner) = (callee.receiver, callee.owner);
    // With a single reference input and a scalar return, the callee can only
    // keep that object through a global. Check that when moving it.
    let references =
      first + parameters.iter().skip(first).filter(|&&parameter| parameter >= types::FIRST_ENUM).count();
    let borrows = references == 1 && result < types::FIRST_ENUM;
    if bound {
      self.lend(receiver_group, borrows, function);
    }
    if !indirect {
      self.use_function(function, node.start);
    }
    let targets = self.match_arguments(function, node, first, indirect && bound)?;
    for (position, (argument, &target)) in call_arguments(node).iter().zip(&targets).enumerate() {
      let value = argument_value(argument);
      let expected = *parameters.get(target).ok_or_else(|| internal("a parameter without type"))?;
      let receiver = target == 0 && has_receiver;
      // A function in a variable takes its exact type, as its own type says.
      if !receiver && !indirect && self.converts_argument(function, target) {
        let (_, group) = self.converted_argument(argument, expected)?;
        self.lend(group, borrows, function);
        continue;
      }
      let (actual, group) = self.expression_value(value, if receiver { types::EMPTY } else { expected })?;
      self.lend(group, borrows, function);
      if receiver {
        if self.layout(actual) == owner {
          self.check_receiver(actual, function, value.whole())?;
          continue;
        }
      } else if actual == expected {
        continue;
      }
      return Err(self.wrong_parameter(argument, (position, target), function, (expected, actual)));
    }
    self.complete_arguments(function, node, first, &targets)?;
    let op = if indirect {
      Op::CallReference { arguments: parameters.len().saturating_sub(first) as u32 }
    } else {
      Op::Call(function)
    };
    let result = self.function(function).result;
    self.emit(op, result, node.mark);
    self.result_group(function);
    Ok(result)
  }

  /// The receiver and the arguments are already on the stack. `EMPTY` if there
  /// is no receiver to check.
  pub(crate) fn call_method(&mut self, method: Method, receiver: Type, span: Span) -> Result<Type> {
    let mut function = method.function;
    if !method.known.is_empty() {
      let scope = self.function(function).scope.clone();
      self.require_bounds(&scope, &method.known, 0, span)?;
      function = self.instantiate_function(function, &method.known, span)?;
    }
    if receiver != types::EMPTY {
      self.check_receiver(receiver, function, span)?;
    }
    self.use_function(function, span);
    let result = self.function(function).result;
    self.emit(Op::Call(function), result, span);
    self.result_group(function);
    Ok(result)
  }

  pub(crate) fn prelude_function(
    &mut self,
    name: &str,
    arguments: &[Type],
    span: Span,
  ) -> Result<FunctionId> {
    let found = self.find_prelude(name).ok_or_else(|| internal("a function of the prelude is missing"))?;
    self.instantiate_function(found, arguments, span)
  }

  pub(crate) fn call_prelude(&mut self, name: &str, arguments: &[Type], span: Span) -> Result<Type> {
    let function = self.prelude_function(name, arguments, span)?;
    self.call_method(Method { function, known: Vec::new() }, types::EMPTY, span)
  }

  pub(crate) fn in_prelude(&self, function: FunctionId) -> bool {
    self.function(function).module == self.prelude()
  }
}
