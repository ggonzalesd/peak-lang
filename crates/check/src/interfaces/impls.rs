//! Declares the impls.

use peak_bytecode::program::{Type, types};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Impl, Item, ItemKind, Module, Name, Script, TypeKind, TypeNode, TypeParameter};
use std::collections::HashSet;
use std::rc::Rc;

use crate::base::{error, internal};
use crate::functions::declare::plain_function;
use crate::generics::scope::with_self;
use crate::state::{Active, Bound, Checker, ImplId, Implementation, InterfaceId, Kind, Scope};

/// What an impl is for.
struct Target {
  ty: Type,
  scope: Scope,
  /// A list, a basic type or a whole family.
  basic: bool,
}

fn parameter(name: &str) -> TypeParameter {
  let name = Name { text: name.into(), span: Span::default(), after: Span::default() };
  TypeParameter { name, is_readonly: false, is_pack: false, bounds: Vec::new() }
}

impl<'t> Checker<'t> {
  /// Some type of this file is an argument of the interface.
  pub(crate) fn has_own_argument(&self, bound: &Bound) -> bool {
    bound.arguments.iter().any(|&argument| {
      let ty = self.layout(argument);
      self.is_named(ty)
        && self.definition(ty).kind != Kind::Parameter
        && self.definition(ty).module == self.module
    })
  }

  /// The type that the only method of the impl returns, or `EMPTY` without it.
  pub(crate) fn impl_output(&mut self, script: &'t Script, position: usize, name: &str) -> Result<Type> {
    for item in script.items.iter().skip(position + 1) {
      let ItemKind::Function(node) = &item.kind else { break };
      if node.owner.is_none() {
        break;
      }
      if &*node.name.text != name {
        continue;
      }
      let written = node.result.as_ref().ok_or_else(|| internal("a method without a result"))?;
      let result = self.annotation(written)?;
      let Some(failure) = &node.error else { return Ok(result) };
      let ty = self.value_annotation(failure)?;
      return self.standard_enum(Kind::Result, result, ty, failure.name.after);
    }
    Ok(types::EMPTY)
  }

  /// The version with unknown types of `Option`, `Result`, a list or a task.
  pub(crate) fn declare_family(&mut self, family: usize, span: Span) -> Result<()> {
    let (option, result, is_list, readonly) =
      (family == 0, family == 1, matches!(family, 2 | 3), family == 3);
    let names = [parameter("T"), parameter("E")];
    let count = 1 + usize::from(result);
    let scope = self.declare_parameters(&Scope::default(), &names[..count])?;
    let first = scope.first().map_or(types::EMPTY, |entry| entry.ty);
    let second = scope.get(1).map_or(types::EMPTY, |entry| entry.ty);
    self.families[family].scope = Some(scope);
    let this = if is_list {
      let list = self.list_type(first, 0);
      if readonly { self.readonly_type(list, span)? } else { list }
    } else if family == 4 {
      self.task_type(first)
    } else {
      let kind = if option { Kind::Option } else { Kind::Result };
      let failure = if result { second } else { types::EMPTY };
      self.standard_enum(kind, first, failure, span)?
    };
    self.families[family].this = this;
    Ok(())
  }

  /// Reads the type with its parameters. If the impl is for every `Box`, it
  /// uses the parameters that `Box` has in its own declaration.
  fn impl_target(&mut self, source: &'t Impl) -> Result<Target> {
    let name = &source.ty.name;
    if self.at_cursor(name) {
      self.offer_targets(source.interface.is_some());
    }
    let scope = self.declare_parameters(&Scope::default(), &source.generics)?;
    let outer = std::mem::replace(&mut self.scope, scope.clone());
    let named = matches!(source.ty.kind, TypeKind::Name { .. });
    self.target = Some(if named { name.span } else { Span::default() });
    let checks = self.bound_checks.len();
    let found = self.annotation(&source.ty);
    self.target = None;
    self.scope = outer;
    let ty = found?;
    self.check_target(ty, source)?;
    for (parameter, entry) in source.generics.iter().zip(scope.iter()) {
      if !self.mentions(ty, entry.ty) {
        let message = format!("'{}' is not in the type of the impl, so nothing decides it", entry.name);
        return Err(error(parameter.name.span, "C315", message));
      }
    }
    let family = self.family(ty);
    let basic = family.is_some() || ty < types::FIRST_ENUM;
    let specific = Target { ty, scope, basic };
    let Some(places) = self.whole_type(&specific) else { return Ok(specific) };
    // The parameters take the limits of the type.
    self.bound_checks.truncate(checks);
    if let Some(group) = family
      && self.families[group].scope.is_none()
    {
      self.declare_family(group, name.span)?;
    }
    let (ty, theirs) = match (family, self.definition(ty).generic) {
      (Some(group), _) => (Some(self.families[group].this), self.families[group].scope.clone()),
      (None, Some(generic)) => (self.generics[generic].this, Some(self.generics[generic].scope.clone())),
      (None, None) => (None, None),
    };
    let (Some(ty), Some(theirs)) = (ty, theirs) else { return Err(internal("a type without parameters")) };
    let mut entries = specific.scope.to_vec();
    for (their, &place) in theirs.iter().zip(&places) {
      let entry = entries.get_mut(place).ok_or_else(|| internal("a parameter without a place"))?;
      entry.ty = their.ty;
      let bounds = self.bound_lists[their.bounds].clone();
      self.bound_lists[entry.bounds].extend(bounds);
    }
    Ok(Target { ty, scope: Rc::new(entries), basic })
  }

  /// Where each argument is in the scope, if the impl is for every version of
  /// the type: all of them are different parameters.
  fn whole_type(&self, target: &Target) -> Option<Vec<usize>> {
    let arguments = match (self.family(target.ty), self.kind(target.ty)) {
      (Some(_), _) => {
        let payloads = self.members(target.ty).iter().map(|member| member.payload);
        payloads.filter(|&ty| ty != types::EMPTY).collect()
      }
      (None, Some(_)) if self.definition(target.ty).generic.is_some() => {
        self.definition(target.ty).arguments.clone()
      }
      _ => return None,
    };
    let place = |ty: &Type| target.scope.iter().position(|entry| entry.ty == *ty);
    let places: Vec<usize> = arguments.iter().map(place).collect::<Option<_>>()?;
    (places.len() == target.scope.len()).then_some(places)
  }

  fn check_target(&self, ty: Type, source: &Impl) -> Result<()> {
    let span = source.ty.name.span;
    let kind = self.kind(ty);
    let named = matches!(kind, Some(Kind::Record | Kind::Enum))
      && self.definition(ty).name.as_ref().is_some_and(|name| !name.is_empty())
      && (self.definition(ty).base.is_none() || self.is_readonly(ty));
    if named {
      return Ok(());
    }
    if matches!(kind, Some(Kind::Array { .. })) {
      return Err(error(span, "C258", "Arrays cannot have an impl, only lists such as T[]"));
    }
    let family = self.family(ty).is_some();
    let basic = family || (ty != types::EMPTY && ty < types::VOID);
    if basic {
      return Ok(());
    }
    let word = if source.interface.is_some() { "for" } else { "impl" };
    let message = format!("Expected a struct, an enum, a list, a task or a basic type after '{word}'");
    Err(error(span, "C258", message))
  }

  pub(crate) fn declare_impl(&mut self, script: &'t Script, position: usize) -> Result<Implementation<'t>> {
    let item: &'t Item = &script.items[position];
    let ItemKind::Impl(source) = &item.kind else { return Err(internal("not an impl")) };
    let name = &source.target;
    let target = self.impl_target(source)?;
    let scope = target.scope.clone();
    self.resolve_bounds(&scope, &source.generics)?;
    let home = match target.basic {
      true => Module::Builtin,
      false => self.definition(target.ty).module,
    };
    let extension = source.interface.is_none()
      && if target.basic { self.module != self.prelude() } else { home != self.module }
      && !self.same_std_module(self.module, home);
    if item.exported && !extension {
      let message = match source.interface.is_some() {
        true => "The impl of an interface is for the whole program. Remove 'export'".into(),
        false => format!("The methods of '{}' go with it. Remove 'export'", name.text),
      };
      return Err(error(item.start, "C312", message));
    }
    let mut result = Implementation {
      item: Some(item),
      target: target.ty,
      scope,
      interface: None,
      arguments: Vec::new(),
      extension,
      is_twin: false,
      is_default: source.is_default,
      replaces: false,
    };
    let Some(node) = &source.interface else { return Ok(result) };
    let outer = std::mem::replace(&mut self.scope, result.scope.clone());
    let bound = self.impl_bound(script, position, node, target.ty)?;
    result.interface = Some(bound.interface);
    result.arguments = bound.arguments.clone();
    let same = self.same_impl(&bound, target.ty).map(|id| &self.implementations[id]);
    if same.is_some_and(|same| same.is_default && !source.is_default) {
      self.check_replacement(name)?;
      result.replaces = true;
    } else {
      if same.is_none_or(|same| !same.replaces) {
        self.check_impl_home(&bound, &target, home, name, node)?;
      }
      self.check_repeated(&bound, target.ty, name, node)?;
    }
    let wanted = self.interfaces[bound.interface].scope.clone();
    let count = wanted.len().saturating_sub(1);
    let arguments = bound.arguments.get(..count).unwrap_or(&bound.arguments);
    self.require_bounds(&wanted, &with_self(target.ty, arguments), 1, node.name.span)?;
    self.scope = outer;
    Ok(result)
  }

  /// The interface of the impl, where `Self` is its target.
  fn impl_bound(
    &mut self,
    script: &'t Script,
    position: usize,
    node: &'t TypeNode,
    target: Type,
  ) -> Result<Bound> {
    let outer = self.active;
    self.active = Some(Active::Pending(self.pending.len()));
    self.pending.push(plain_function("".into(), self.module, target));
    let mut bound = self.applied_interface(node, target, true)?;
    let count = self.interfaces[bound.interface].scope.len() - 1;
    let written = crate::types::written_arguments(node).len();
    if self.has_output(bound.interface) && written < count {
      let method = self.declared_methods(bound.interface).first();
      let method = method.ok_or_else(|| internal("an interface without methods"))?;
      let output = self.impl_output(script, position, &method.name.text)?;
      if output != types::EMPTY
        && let Some(last) = bound.arguments.get_mut(count.saturating_sub(1))
      {
        *last = output;
      }
    }
    self.pending.pop();
    self.active = outer;
    Ok(bound)
  }

  fn check_impl_home(
    &self,
    bound: &Bound,
    target: &Target,
    home: Module,
    name: &Name,
    node: &TypeNode,
  ) -> Result<()> {
    let own = self.has_own_argument(bound);
    let interface = self.interfaces[bound.interface].module;
    let wanted = &node.name.text;
    // A std module always loads all its files.
    if self.same_std_module(self.module, interface) || self.same_std_module(self.module, home) {
      return Ok(());
    }
    if target.basic && !own && interface != self.module {
      let message = format!("This impl must be in the file that declares '{wanted}'");
      return Err(error(name.span, "C326", message));
    }
    if home != self.module && !own && interface != self.module {
      let message = format!("This impl must be in the file that declares '{wanted}' or '{}'", name.text);
      return Err(error(name.span, "C326", message));
    }
    Ok(())
  }

  /// The files of a std module work as one.
  pub(crate) fn same_std_module(&self, left: Module, right: Module) -> bool {
    let of = |module: Module| match module {
      Module::File(file) => self.tree.scripts.get(file as usize).and_then(|script| script.std_module()),
      Module::Builtin => None,
    };
    of(left).is_some_and(|name| of(right) == Some(name))
  }

  /// The impl of exactly the same interface and type.
  fn same_impl(&self, bound: &Bound, target: Type) -> Option<ImplId> {
    let count = bound.arguments.len() - usize::from(self.has_output(bound.interface));
    self.implementations.iter().position(|other| {
      other.interface == Some(bound.interface)
        && other.target == target
        && other.arguments.get(..count) == bound.arguments.get(..count)
    })
  }

  /// With a package that could replace it too, what the program does would
  /// depend on what it installs.
  fn check_replacement(&self, name: &Name) -> Result<()> {
    if self.in_program(self.module) {
      return Ok(());
    }
    let message =
      "Only the program that runs can replace a 'default impl', and this is a package that it uses";
    Err(error(name.span, "C326", message))
  }

  /// Peak never chooses between two impls for the same type.
  fn check_repeated(&self, bound: &Bound, target: Type, name: &Name, node: &TypeNode) -> Result<()> {
    let count = bound.arguments.len() - usize::from(self.has_output(bound.interface));
    let wanted = bound.arguments.get(..count).unwrap_or_default();
    let repeated = self.implementations.iter().find(|other| {
      let arguments = other.arguments.iter().copied().zip(wanted.iter().copied());
      let pairs: Vec<(Type, Type)> = std::iter::once((other.target, target)).chain(arguments).collect();
      !other.is_twin && other.interface == Some(bound.interface) && self.overlap_all(&pairs)
    });
    let Some(other) = repeated else { return Ok(()) };
    let message = match other.target == target {
      true => format!("'{}' already implements '{}'", name.text, node.name.text),
      false => format!(
        "The impl of '{}' for '{}' and this one are for the same types",
        node.name.text,
        clip(&self.type_text(other.target), 80)
      ),
    };
    Err(error(name.span, "C324", message))
  }

  fn replaced_by(&self, found: &Implementation<'t>) -> Option<ImplId> {
    let bound = Bound { interface: found.interface?, arguments: found.arguments.clone() };
    if found.replaces { self.same_impl(&bound, found.target) } else { None }
  }

  /// Nothing in the impl changes its receiver.
  fn keeps_receiver(&self, found: &Implementation<'t>) -> bool {
    match (found.item.map(|item| &item.kind), found.interface) {
      (Some(ItemKind::Impl(source)), Some(interface)) => {
        (source.is_readonly || self.keeps_this(interface)) && !self.makes_self(interface)
      }
      (Some(ItemKind::Impl(source)), None) => source.is_readonly,
      _ => false,
    }
  }

  /// The interface is a `readonly interface`.
  pub(crate) fn keeps_this(&self, interface: InterfaceId) -> bool {
    matches!(self.interfaces[interface].item.kind, ItemKind::Interface { is_readonly: true, .. })
  }

  /// The two impls are of one interface and for some type in common.
  fn meets(&self, one: &Implementation<'t>, other: &Implementation<'t>) -> bool {
    let arguments = one.arguments.iter().copied().zip(other.arguments.iter().copied());
    let count = one.arguments.len() - one.interface.map_or(0, |id| usize::from(self.has_output(id)));
    let pairs: Vec<(Type, Type)> =
      std::iter::once((one.target, other.target)).chain(arguments.take(count)).collect();
    one.interface.is_some() && one.interface == other.interface && self.overlap_all(&pairs)
  }

  /// Adds the impl, and its version for the readonly type if it has one. The
  /// one that a program writes for that type goes before it.
  fn add_impl(&mut self, found: Implementation<'t>) -> Result<()> {
    let span = found.item.map_or(Span::default(), |item| item.start);
    let twin = match self.keeps_receiver(&found) {
      true => self.readonly_type(found.target, span)?,
      false => found.target,
    };
    let same = |ty: Type| if ty == found.target { twin } else { ty };
    let other = (twin != found.target).then(|| Implementation {
      target: twin,
      arguments: found.arguments.iter().map(|&ty| same(ty)).collect(),
      is_twin: true,
      ..found.clone()
    });
    let other = other.filter(|twin| !self.implementations.iter().any(|known| self.meets(known, twin)));
    let hidden: Vec<bool> =
      self.implementations.iter().map(|known| known.is_twin && self.meets(known, &found)).collect();
    let mut hidden = hidden.into_iter();
    self.implementations.retain(|_| hidden.next() != Some(true));
    for found in std::iter::once(found).chain(other) {
      match self.replaced_by(&found) {
        Some(default) => self.implementations[default] = found,
        None => self.implementations.push(found),
      }
    }
    Ok(())
  }

  /// Nobody can have a readonly value of some types, such as a file.
  fn drop_useless_twins(&mut self) -> Result<()> {
    let mut useless = Vec::with_capacity(self.implementations.len());
    for index in 0..self.implementations.len() {
      let found = &self.implementations[index];
      let (is_twin, target) = (found.is_twin, found.target);
      useless.push(is_twin && self.unfreezable(target, &mut HashSet::new())?.is_some());
    }
    let mut useless = useless.into_iter();
    self.implementations.retain(|_| useless.next() != Some(true));
    Ok(())
  }

  pub(crate) fn declare_impls(&mut self) -> Result<()> {
    let tree = self.tree;
    for (module, script) in tree.scripts.iter().enumerate() {
      self.module = Module::File(module as u32);
      for (position, item) in script.items.iter().enumerate() {
        if matches!(item.kind, ItemKind::Impl(_)) {
          let found = self.attempt(|checker| checker.declare_impl(script, position));
          let Some(found) = found else { continue };
          // The default one goes before, because this file names its types.
          self.attempt(|checker| checker.add_impl(found));
        }
      }
    }
    self.module = Module::File(tree.scripts.len() as u32);
    self.impls_ready = true;
    self.drop_useless_twins()?;
    let outer = self.scope.clone();
    for index in 0..self.bound_checks.len() {
      let check = self.bound_checks[index].clone();
      self.scope = check.scope;
      self
        .attempt(|checker| checker.require_bounds(&check.wanted, &check.arguments, check.first, check.span));
    }
    self.scope = outer;
    for (ty, span, _) in std::mem::take(&mut self.unfrozen) {
      self.attempt(|checker| checker.require_freezable(ty, span));
    }
    Ok(())
  }
}
