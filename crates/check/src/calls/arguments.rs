//! Matches the arguments of a call with the parameters.

use crate::base::{error, internal};
use crate::notes::Meaning;
use crate::state::Checker;
use peak_bytecode::program::types;
use peak_ir::{FunctionId, Op};
use peak_source::{Diagnostic, Result, Span};
use peak_syntax::ast::{Expr, ExprKind, Name};

impl<'t> Checker<'t> {
  /// The parameter that each argument gives. The ones without a name go first,
  /// in order.
  pub(crate) fn match_arguments(
    &self,
    function: FunctionId,
    node: &'t Expr,
    first: usize,
    extra_receiver: bool,
  ) -> Result<Vec<usize>> {
    let arguments = call_arguments(node);
    let declared = self.function(function);
    let origin = self.function(self.origin_of(function));
    let count = declared.parameters.len();
    let mut targets = Vec::with_capacity(arguments.len());
    let mut given = vec![false; count];
    let mut named: Option<&Name> = None;
    for (position, argument) in arguments.iter().enumerate() {
      let mut target = first + position;
      if let ExprKind::Named { name, .. } = &argument.kind {
        named = Some(name);
        // A generic function knows the names of the interface.
        target = [declared.node, origin.contract]
          .into_iter()
          .flatten()
          .find_map(|names| {
            (first..count).find(|&index| {
              let receiver = declared.receiver && index == 0;
              !receiver && names.parameters.get(index).is_some_and(|found| found.name.text == name.text)
            })
          })
          .unwrap_or(count);
        if target == count {
          let message = format!("'{}' has no parameter '{}'", declared.name, name.text);
          return Err(error(name.span, "C331", message));
        }
        if given.get(target).is_some_and(|given| *given) {
          return Err(error(name.span, "C331", format!("'{}' already has a value", name.text)));
        }
        let nodes = [declared.node, origin.contract].into_iter().flatten();
        let mut parameters = nodes.filter_map(|node| node.parameters.get(target));
        let place = parameters.find(|found| found.name.text == name.text).map(|found| found.name.span);
        self.note(name, place, Meaning::Parameter, || self.type_text(declared.parameters[target]));
      } else {
        if let Some(named) = named {
          let message = format!("Put the arguments without a name before '{}'", named.text);
          return Err(error(argument.start, "C331", message));
        }
        if target >= count {
          let span = unexpected_argument(node, count.saturating_sub(first));
          if extra_receiver {
            let message = format!("Bound method '{}' already has a receiver", declared.name);
            return Err(error(span, "C263", message));
          }
          return Err(error(span, "C100", "Expected ')'"));
        }
      }
      *given.get_mut(target).ok_or_else(|| internal("an argument without parameter"))? = true;
      targets.push(target);
    }
    for (index, given) in given.iter().enumerate().skip(first) {
      // An editor wants to know about the arguments that are already there.
      // The call fails later.
      let exploring = self.notes.is_some() && !arguments.is_empty();
      if !given && !exploring && origin.defaults.get(index).copied().flatten().is_none() {
        let parameter = declared.node.and_then(|node| node.parameters.get(index));
        let parameter = parameter.ok_or_else(|| internal("a parameter without name"))?;
        let message = format!("'{}' needs the argument '{}'", declared.name, parameter.name.text);
        return Err(error(node.close, "C331", message));
      }
    }
    Ok(targets)
  }

  /// Adds the default values after the given arguments, and puts every one in
  /// the order of the parameters.
  pub(crate) fn complete_arguments(
    &mut self,
    function: FunctionId,
    node: &'t Expr,
    first: usize,
    targets: &[usize],
  ) -> Result<()> {
    let count = self.function(function).parameters.len().saturating_sub(first);
    let mut position = call_arguments(node).len() as u32;
    let mut order = vec![0u32; count];
    let mut given = vec![false; count];
    for (argument, target) in targets.iter().enumerate() {
      let at = target.wrapping_sub(first);
      let (Some(slot), Some(given)) = (order.get_mut(at), given.get_mut(at)) else {
        return Err(internal("an argument without parameter"));
      };
      *slot = argument as u32;
      *given = true;
    }
    for (index, (slot, given)) in order.iter_mut().zip(given).enumerate() {
      if given {
        continue;
      }
      let origin = self.function(self.origin_of(function));
      let default = origin.defaults.get(index + first).copied().flatten();
      let mut default = default.ok_or_else(|| internal("a parameter without default"))?;
      let scope = &self.function(function).scope;
      if !scope.is_empty() {
        let types: Vec<_> = scope.iter().map(|entry| entry.ty).collect();
        default = self.instantiate_function(default, &types, node.start)?;
      }
      self.use_function(default, node.start);
      let result = self.function(default).result;
      self.emit(Op::Call(default), result, node.close);
      *slot = position;
      position += 1;
    }
    let sorted = order.iter().enumerate().all(|(index, &source)| source as usize == index);
    if !sorted {
      self.emit(Op::Arrange { order }, types::EMPTY, node.mark);
    }
    Ok(())
  }
}

pub(crate) fn call_arguments(call: &Expr) -> &[Expr] {
  match &call.kind {
    ExprKind::Call { arguments, .. } => arguments,
    _ => &[],
  }
}

/// Where the parser of a call with `index` arguments would stop.
pub(crate) fn unexpected_argument(call: &Expr, index: usize) -> Span {
  let arguments = call_arguments(call);
  match index.checked_sub(1) {
    Some(last) => arguments.get(last).map_or(call.close, |argument| argument.after),
    None => arguments.first().map_or(call.close, |argument| argument.start),
  }
}

pub(crate) fn wrong_argument(argument: &Expr, position: usize, function: &str) -> Box<Diagnostic> {
  // The program does not write the place where a decorator was put.
  let position = if function.starts_with('@') { position.saturating_sub(1) } else { position };
  let message = match &argument.kind {
    ExprKind::Named { name, .. } => format!("Wrong type for '{}' of '{function}'", name.text),
    _ => format!("Wrong type for argument {position} of '{function}'"),
  };
  error(argument.after, "C210", message)
}

pub(crate) fn only_argument(call: &Expr) -> Result<&Expr> {
  match call_arguments(call) {
    [] => Err(error(call.close, "C104", "Expected an expression")),
    [only] => Ok(only),
    _ => Err(error(unexpected_argument(call, 1), "C100", "Expected ')'")),
  }
}

pub(crate) fn argument_value(argument: &Expr) -> &Expr {
  match &argument.kind {
    ExprKind::Named { value, .. } => value,
    _ => argument,
  }
}
