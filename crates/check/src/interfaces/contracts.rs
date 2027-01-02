//! Checks that an impl has what its interface asks for.

use peak_bytecode::program::{Type, types};
use peak_bytecode::text::TEXT_METHODS;
use peak_ir::FunctionId;
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{ItemKind, Name, TypeNode};

use crate::base::{error, internal};
use crate::lists::is_list_method;
use crate::state::{Checker, ImplId, InterfaceId, Kind, Node};

const SIGNATURE_BYTES: usize = 199;
const SIGNATURE_STOP: usize = 190;

impl<'t> Checker<'t> {
  /// What replaces the parameters of a method of the interface in the impl.
  fn method_types(&self, wanted: FunctionId, implementation: ImplId) -> Result<Vec<Type>> {
    let found = &self.implementations[implementation];
    let interface = found.interface.ok_or_else(|| internal("an impl without an interface"))?;
    let shared = self.interfaces[interface].scope.len();
    let mut result: Vec<Type> = self.function(wanted).scope.iter().map(|entry| entry.ty).collect();
    let own = std::iter::once(&found.target).chain(&found.arguments);
    for (place, &ty) in result.iter_mut().take(shared).zip(own) {
      *place = ty;
    }
    Ok(result)
  }

  pub(crate) fn matches_interface(
    &mut self,
    method: FunctionId,
    wanted: FunctionId,
    implementation: ImplId,
  ) -> Result<bool> {
    let found = &self.implementations[implementation];
    let interface = found.interface.ok_or_else(|| internal("an impl without an interface"))?;
    let (own, shared) = (found.scope.len(), self.interfaces[interface].scope.len());
    let (source, target) = (self.function(method), self.function(wanted));
    if source.receiver != target.receiver
      || source.parameters.len() != target.parameters.len()
      || source.scope.len() + shared != target.scope.len() + own
    {
      return Ok(false);
    }
    let receiver = usize::from(source.receiver);
    let (given, asked) = (source.parameters.clone(), target.parameters.clone());
    let (result, expected) = (source.result, target.result);
    let (method_scope, scope) = (source.scope.clone(), target.scope.clone());
    let mut types = self.method_types(wanted, implementation)?;
    let extra = method_scope.iter().skip(own);
    for (place, entry) in types.iter_mut().skip(shared).zip(extra) {
      *place = entry.ty;
    }
    let none = Span::default();
    for (&actual, &pattern) in given.iter().zip(&asked).skip(receiver) {
      if actual != self.replace(&scope, &types, pattern, none)? {
        return Ok(false);
      }
    }
    if result != self.replace(&scope, &types, expected, none)? {
      return Ok(false);
    }
    // The method cannot ask its own parameters for more than the interface.
    for (entry, theirs) in method_scope.iter().skip(own).zip(scope.iter().skip(shared)) {
      for bound in self.bound_lists[entry.bounds].clone() {
        let given = self.bound_lists[theirs.bounds].clone();
        let mut found = false;
        for candidate in given {
          if found {
            break;
          }
          found = candidate.interface == bound.interface;
          let count = self.interfaces[bound.interface].scope.len() - 1;
          for (&pattern, &actual) in candidate.arguments.iter().zip(&bound.arguments).take(count) {
            if !found {
              break;
            }
            found = self.replace(&scope, &types, pattern, none)? == actual;
          }
        }
        if !found {
          return Ok(false);
        }
      }
    }
    Ok(true)
  }

  /// How the impl has to write the method.
  pub(crate) fn signature(&mut self, wanted: FunctionId, implementation: ImplId) -> Result<String> {
    let types = self.method_types(wanted, implementation)?;
    let found = self.function(wanted);
    let node = found.node.ok_or_else(|| internal("a method without a node"))?;
    let (receiver, parameters) = (found.receiver, found.parameters.clone());
    let (scope, result) = (found.scope.clone(), found.result);
    let start = if receiver { "" } else { "static " };
    let mut text = format!("{start}fn {}(", clip(&found.name, 60));
    let none = Span::default();
    for (index, (&ty, parameter)) in parameters.iter().zip(&node.parameters).enumerate() {
      if text.len() >= SIGNATURE_STOP {
        break;
      }
      let ty = self.replace(&scope, &types, ty, none)?;
      if index == 0 && receiver {
        text.push_str("this");
      } else {
        let comma = if index > 0 { ", " } else { "" };
        text.push_str(&format!("{comma}{}: {}", parameter.name.text, self.type_text(ty)));
      }
    }
    let result = self.replace(&scope, &types, result, none)?;
    if text.len() < SIGNATURE_STOP {
      text.push_str(&format!(") -> {}", self.type_text(result)));
    }
    let length = clip(&text, SIGNATURE_BYTES).len();
    text.truncate(length);
    Ok(text)
  }

  /// A call can use the names of the parameters in the impl or in the
  /// interface.
  pub(crate) fn set_contract(
    &mut self,
    method: FunctionId,
    wanted: Node<'t>,
    interface: InterfaceId,
  ) -> Result<()> {
    let node = self.function(method).node.ok_or_else(|| internal("a method without a node"))?;
    let count = self.function(method).parameters.len();
    for (i, parameter) in node.parameters.iter().enumerate().take(count) {
      for (j, other) in wanted.parameters.iter().enumerate().take(count) {
        if i != j && parameter.name.text == other.name.text {
          let message = format!(
            "'{}' is the name of another parameter in '{}'",
            other.name.text,
            self.interface_name(interface)
          );
          return Err(error(parameter.name.span, "C331", message));
        }
      }
    }
    self.function_mut(method).contract = Some(wanted);
    Ok(())
  }

  /// The name of the target and the interface that the impl writes.
  fn impl_names(&self, implementation: ImplId) -> Result<(&'t Name, &'t TypeNode)> {
    let item = self.implementations[implementation].item;
    match item.map(|item| &item.kind) {
      Some(ItemKind::Impl(source)) => match &source.interface {
        Some(node) => Ok((&source.target, node)),
        None => Err(internal("an impl without an interface")),
      },
      _ => Err(internal("an impl without a declaration")),
    }
  }

  /// A name must mean the same method in the type and in every interface.
  pub(crate) fn check_impl(&mut self, implementation: ImplId) -> Result<()> {
    let found = self.implementations[implementation].interface;
    let interface = found.ok_or_else(|| internal("an impl without an interface"))?;
    if self.implementations[implementation].is_twin {
      return self.share_contracts(implementation, interface);
    }
    self.check_extra_methods(implementation, interface)?;
    for method in self.declared_methods(interface) {
      self.check_method(implementation, interface, &method.name.text)?;
    }
    Ok(())
  }

  /// The impl that was written already has the errors of its readonly version.
  fn share_contracts(&mut self, implementation: ImplId, interface: InterfaceId) -> Result<()> {
    for id in 0..self.next_function() {
      let function = self.function(id);
      if function.implementation != Some(implementation) || function.origin.is_some() {
        continue;
      }
      let wanted = self.find_function(self.interfaces[interface].this, &function.name);
      if let Some(node) = wanted.and_then(|wanted| self.function(wanted).node) {
        self.set_contract(id, node, interface)?;
      }
    }
    Ok(())
  }

  fn check_extra_methods(&self, implementation: ImplId, interface: InterfaceId) -> Result<()> {
    let this = self.interfaces[interface].this;
    for function in &self.functions {
      if function.implementation != Some(implementation) || function.origin.is_some() {
        continue;
      }
      let node = function.node.ok_or_else(|| internal("a method without a node"))?;
      if !node.is_default && self.find_function(this, &function.name).is_none() {
        let (target, written) = self.impl_names(implementation)?;
        let message = format!(
          "'{}' has no method '{}'. Put it in 'impl {}'",
          written.name.text, function.name, target.text
        );
        return Err(error(node.name.span, "C322", message));
      }
    }
    Ok(())
  }

  /// The method that the type has with this name: one of this impl, or else
  /// the one of another place.
  fn method_for(&self, implementation: ImplId, name: &str) -> Option<FunctionId> {
    let found = &self.implementations[implementation];
    let mut method = None;
    for (index, other) in self.functions.iter().enumerate() {
      if other.origin.is_some()
        || &*other.name != name
        || self.is_extension(index as FunctionId)
        || !self.overlap(other.owner, found.target)
      {
        continue;
      }
      let mine = other.implementation == Some(implementation);
      let source = self.implementation_of(other.implementation);
      if mine || source.is_none_or(|id| self.implementations[id].interface != found.interface) {
        method = Some(index as FunctionId);
      }
      if method.is_some_and(|id| self.function(id).implementation != Some(implementation)) {
        break;
      }
    }
    method
  }

  /// A method of the language or of an earlier impl with the same name.
  fn check_taken(&self, implementation: ImplId, name: &str) -> Result<()> {
    let target = self.implementations[implementation].target;
    let (own, _) = self.impl_names(implementation)?;
    let repeated = |what: String| Err(error(own.span, "C324", what));
    if self.has_kind(target, Kind::List) && is_list_method(name) {
      return repeated(format!("Lists already have a method '{name}'"));
    }
    if target == types::TEXT && TEXT_METHODS.iter().any(|method| method.name == name) {
      return repeated(format!("'string' already has a method '{name}'"));
    }
    Ok(())
  }

  fn check_other_impls(&self, implementation: ImplId, interface: InterfaceId, name: &str) -> Result<()> {
    let target = self.implementations[implementation].target;
    let (own, _) = self.impl_names(implementation)?;
    for (index, other) in self.implementations.iter().enumerate().take(implementation) {
      let Some(theirs) = other.interface else { continue };
      if theirs != interface
        && self.overlap(other.target, target)
        && self.find_function(self.interfaces[theirs].this, name).is_some()
      {
        let (_, written) = self.impl_names(index)?;
        let message =
          format!("'{}' already gets '{name}' from the interface '{}'", own.text, written.name.text);
        return Err(error(own.span, "C324", message));
      }
    }
    Ok(())
  }

  fn check_method(&mut self, implementation: ImplId, interface: InterfaceId, name: &str) -> Result<()> {
    let this = self.interfaces[interface].this;
    let wanted = self.find_function(this, name);
    let wanted = wanted.ok_or_else(|| internal("a method of an interface is missing"))?;
    let method = self.method_for(implementation, name);
    let target = self.implementations[implementation].target;
    let (own, written) = self.impl_names(implementation)?;
    self.check_taken(implementation, name)?;
    let foreign = method.filter(|&id| self.function(id).implementation != Some(implementation));
    if let Some(node) = foreign.and_then(|id| self.function(id).node) {
      let message = format!("'{}' also gets '{name}' from the interface '{}'", own.text, written.name.text);
      return Err(error(node.name.span, "C324", message));
    }
    self.check_other_impls(implementation, interface, name)?;
    if self.find_member(target, name).is_some() {
      let what = if self.is_enum(target) { "variant" } else { "field" };
      let message = format!("Method '{name}' conflicts with a {what}");
      return Err(error(own.span, "C257", message));
    }
    let node = self.function(wanted).node.ok_or_else(|| internal("a method without a node"))?;
    if method.is_none() && node.is_required {
      self.require_declared(name)?;
      let signature = self.signature(wanted, implementation)?;
      let message = format!("'{}' needs '{}'", own.text, clip(&signature, 180));
      return Err(error(own.span, "C322", message));
    }
    if let Some(method) = method {
      if !self.matches_interface(method, wanted, implementation)? {
        let at = self.function(method).node.ok_or_else(|| internal("a method without a node"))?;
        let signature = self.signature(wanted, implementation)?;
        let message = format!("'{}' asks for '{}'", written.name.text, clip(&signature, 180));
        return Err(error(at.name.span, "C323", message));
      }
      self.set_contract(method, node, interface)?;
    }
    if self.is_standard(interface, "Iterable") {
      self.check_iterate(implementation, method)?;
    }
    Ok(())
  }

  /// `iterate` returns a list or an iterator of the items.
  fn check_iterate(&mut self, implementation: ImplId, method: Option<FunctionId>) -> Result<()> {
    let arguments = &self.implementations[implementation].arguments;
    let (Some(&expected), Some(&output)) = (arguments.first(), arguments.get(1)) else {
      return Err(internal("'Iterable' without its arguments"));
    };
    let actual = match self.is_list(output) {
      true => Some(self.payload_type(output, 0)),
      false => {
        let found = self.written_implementation(output, "Iterator")?;
        found.and_then(|found| found.first().copied())
      }
    };
    if actual == Some(expected) {
      return Ok(());
    }
    let method = method.and_then(|id| self.function(id).node);
    let node = method.ok_or_else(|| internal("'Iterable' without 'iterate'"))?;
    let text = self.type_text(expected);
    let text = clip(&text, 90);
    let message = format!("'iterate' must return {text}[] or an Iterator<{text}>");
    Err(error(node.name.span, "C323", message))
  }
}
