//! Method calls and method references.

use crate::base::{error, internal};
use crate::expressions::expression::{ChainKind, upcoming};
use crate::functions::lookup::Method;
use crate::notes::Meaning;
use crate::state::{Chain, Checker, Kind};
use crate::types::plain_definition;
use peak_bytecode::program::{Type, types};
use peak_ir::{FunctionId, Op};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Expr, ExprKind, Name};

impl<'t> Checker<'t> {
  /// Lets a generic function call the method of an operator on a basic type.
  /// `EMPTY` if it is not one.
  pub(crate) fn builtin_method(&mut self, ty: Type, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    let ExprKind::Member { name, .. } = &node.kind else {
      return Err(internal("not a member"));
    };
    if upcoming(chain, ChainKind::Call).is_none() || self.kind(ty) == Some(Kind::Parameter) {
      return Ok(types::EMPTY);
    }
    for interface in 0..self.interfaces.len() {
      let declared = &self.interfaces[interface];
      if declared.module != self.prelude() {
        continue;
      }
      let Some(first) = self.declared_methods(interface).first() else {
        continue;
      };
      if first.name.text != name.text {
        continue;
      }
      let owner = self.method_owner(ty);
      if &*name.text == "iterate"
        || self.builtin_arguments(owner, interface)?.is_none()
        || self.find_member(ty, &name.text).is_some()
        || self.find_method(owner, &name.text)?.is_some()
      {
        return Ok(types::EMPTY);
      }
      let function = self.prelude_function(&name.text, &[owner], name.span)?;
      self.note(name, Some(first.name.span), Meaning::Method, String::new);
      let origin = self.origin_of(function);
      self.function_mut(origin).contract = Some(first);
      let call = chain.nodes.get(chain.next).copied().ok_or_else(|| internal("a method without call"))?;
      chain.next += 1;
      return self.call_function(function, call, true, false);
    }
    Ok(types::EMPTY)
  }

  fn usable_method(&mut self, owner: Type, shown: &str, name: &Name, bound: bool) -> Result<Method> {
    let found = self.find_method(owner, &name.text)?;
    let Some(method) = found else {
      if let Some(problem) = self.changing_method(owner, name)? {
        return Err(problem);
      }
      let limited = self.kind(owner) == Some(Kind::Parameter)
        && self.parameter_bounds(owner).is_some_and(|id| !self.bound_lists[id].is_empty());
      let message = if limited {
        format!("No interface of '{shown}' has the method '{}'", name.text)
      } else if &*name.text == "output" && self.generator_kind(owner).is_some() {
        "This generator has no output. Its function needs it, as in 'yield int -> string'".into()
      } else if let Some(message) = self.unseen_method(owner, &name.text) {
        message
      } else if let Some(other) = self.other_version(owner, &name.text) {
        let actual = self.type_text(owner);
        format!("'{}' has no method '{}'. Only '{}' has it", clip(&actual, 80), name.text, clip(&other, 80))
      } else {
        format!("Unknown method '{}' of '{shown}'{}", name.text, self.similar_method(owner, &name.text))
      };
      return Err(error(name.span, "C256", message));
    };
    self.note_function(name, method.function);
    let function = self.function(method.function);
    let receiver = function.receiver;
    if !self.can_call(method.function, owner) {
      let message = format!("Method '{}' is private to '{shown}'", name.text);
      return Err(error(name.span, "C269", message));
    }
    if bound && !receiver {
      let message = format!("Call '{shown}.{}' on the type", name.text);
      return Err(error(name.span, "C259", message));
    }
    Ok(method)
  }

  /// The version of this type that has the method, if its impl is only for it.
  fn other_version(&self, owner: Type, name: &str) -> Option<String> {
    let generic = |ty: Type| (ty >= types::FIRST_ENUM).then(|| self.definition(ty).generic).flatten();
    let wanted = generic(owner)?;
    let mut named = self.functions_named(name).iter().map(|&id| self.function(id));
    let found = named.find(|function| function.origin.is_none() && generic(function.owner) == Some(wanted));
    found.map(|function| self.type_text(function.owner))
  }

  /// An open receiver is a generic type with unknown arguments.
  pub(crate) fn method_call(
    &mut self,
    receiver: Type,
    open: bool,
    node: &'t Expr,
    bound: bool,
    chain: &mut Chain<'t>,
  ) -> Result<Type> {
    let ExprKind::Member { name, ty: written, .. } = &node.kind else {
      return Err(internal("not a member"));
    };
    let owner = self.method_owner(receiver);
    // An anonymous type has no name to show.
    let shown = if owner < types::FIRST_ENUM || self.is_list(owner) || self.is_readonly(owner) {
      self.type_text(owner)
    } else {
      self.definition(owner).name.as_deref().unwrap_or("").to_owned()
    };
    let mut found = self.usable_method(owner, &shown, name, bound)?;
    let method = found.function;
    let arguments = upcoming(chain, ChainKind::Call);
    let choices = self.named_methods(owner, &name.text)?;
    if choices.len() > 1
      && let Some(call) = arguments
      && !open
      && written.is_none()
    {
      chain.next += 1;
      return self.overloaded_call(&choices, call, receiver, bound);
    }
    if self.kind(owner) == Some(Kind::Parameter) && self.in_prelude(method) && &*name.text == "iterate" {
      return Err(error(name.span, "C316", format!("Use 'for' to visit '{shown}'")));
    }
    if open {
      found.known.clear();
    }
    if self.function(method).scope.len() > found.known.len() {
      let Some(call) = arguments else {
        let message = format!("Call the generic method '{}' directly", name.text);
        return Err(error(name.span, "C316", message));
      };
      chain.next += 1;
      let hint = self.final_type(chain);
      return self.generic_call(found, call, receiver, bound, written.as_deref(), hint);
    }
    if written.is_some() {
      let message = format!("'{}' has no type parameters", name.text);
      return Err(error(name.span, "C315", message));
    }
    let mut function = method;
    if !found.known.is_empty() {
      let scope = self.function(method).scope.clone();
      self.require_bounds(&scope, &found.known, 0, name.span)?;
      function = self.instantiate_function(method, &found.known, name.span)?;
    }
    if bound {
      self.check_receiver(receiver, function, name.span)?;
      self.reject_copy_call(node, function, name.span);
    }
    if let Some(call) = arguments {
      chain.next += 1;
      return self.call_function(function, call, bound, false);
    }
    if !self.is_struct(owner) {
      let message = format!("Call the method '{}'. Only methods of structs can be stored", name.text);
      return Err(error(name.after, "C316", message));
    }
    Ok(self.method_reference(function, bound, name.span))
  }

  fn method_reference(&mut self, function: FunctionId, bound: bool, span: Span) -> Type {
    self.use_function(function, span);
    // Keep bound and unbound references distinct even for the same method.
    let side = usize::from(bound);
    let mut reference = self.function(function).references[side];
    if reference == types::EMPTY {
      let kind = Kind::Method { function, bound };
      reference = self.register_type(plain_definition(None, kind, Vec::new()));
      self.function_mut(function).references[side] = reference;
    }
    self.emit(Op::Method, reference, span);
    reference
  }
}
