//! `derive for Encode { ... }`: the functions that write the impl of an
//! interface for `@derive`. Their names start with `@`, which a program cannot
//! write.

use std::rc::Rc;

use peak_source::{Diagnostic, Result, Span};

use super::Parser;
use super::functions::Declaration;
use crate::ast::{FunctionNode, Item, ItemKind, Name};
use crate::derive::{method_of, recipe_name};
use crate::error;
use crate::lexer::TokenKind;

/// What the compiler gives to a function of a recipe, by the name of the
/// parameter. The ones of the method have their own names.
type Given = &'static [&'static str];

/// For a method with `this`.
const READS: [(&str, Given); 4] = [
  ("field", &["name", "value", "field", "owner"]),
  ("finish", &["fields", "value", "owner"]),
  ("part", &["name", "value", "position", "count", "owner"]),
  ("variant", &["name", "parts", "owner"]),
];

/// For a static method that gives a `Self`.
const MAKES: [(&str, Given); 4] = [
  ("field", &["name", "field", "owner"]),
  ("variant", &["name", "owner"]),
  ("part", &["name", "position", "count", "owner"]),
  ("no_variant", &["names", "owner"]),
];

impl Parser<'_> {
  /// `derive` can also be the name of something else.
  pub(super) fn at_recipe(&mut self) -> bool {
    self.word("derive") && self.peek().is_word("for")
  }

  /// Its functions are items too.
  pub(super) fn recipe(&mut self, items: &mut Vec<Item>, start: Span, exported: bool) -> Result<()> {
    self.advance()?;
    self.advance()?;
    let interface = self.identifier()?;
    self.expect(TokenKind::OpenBrace)?;
    let mut functions: Vec<FunctionNode> = Vec::new();
    while !self.take(TokenKind::CloseBrace)? {
      let start = self.mark();
      match self.recipe_function(&functions) {
        Ok(function) => functions.push(function),
        Err(problem) => self.recover(start, problem)?,
      }
    }
    for mut function in functions {
      function.name.text = recipe_name(&interface.text, &function.name.text);
      let start = function.name.span;
      items.push(Item { start, exported, kind: ItemKind::Function(Rc::new(function)) });
    }
    items.push(Item { start, exported, kind: ItemKind::Derive { interface } });
    Ok(())
  }

  fn recipe_function(&mut self, others: &[FunctionNode]) -> Result<FunctionNode> {
    self.keyword("fn")?;
    if others.iter().any(|other| *other.name.text == *self.current.text) {
      return Err(self.fail("C365", format!("Repeated function '{}'", self.current.text)));
    }
    self.function(Declaration { in_recipe: true, ..Declaration::default() })
  }
}

/// Needs the whole file, because the interface can go after its recipe.
pub(super) fn check_recipes(items: &[Item], errors: &mut Vec<Diagnostic>) {
  let recipes = items.iter().enumerate().filter_map(|(at, item)| match &item.kind {
    ItemKind::Derive { interface } => Some((at, interface)),
    _ => None,
  });
  for (at, interface) in recipes {
    let before = items.get(..at).unwrap_or_default().iter();
    let repeated = before.clone().any(
      |item| matches!(&item.kind, ItemKind::Derive { interface: other } if other.text == interface.text),
    );
    let result = if repeated {
      Err(problem(interface, format!("'{}' already has a 'derive for'", interface.text)))
    } else {
      check_recipe(items, interface)
    };
    if let Err(problem) = result {
      errors.push(*problem);
    }
  }
}

fn problem(name: &Name, message: String) -> Box<Diagnostic> {
  error(name.span, "C365", message)
}

fn check_recipe(items: &[Item], interface: &Name) -> Result<()> {
  let found = items.iter().find_map(|item| match &item.kind {
    ItemKind::Interface { name, generics, methods, .. } if name.text == interface.text => {
      Some((generics, methods))
    }
    _ => None,
  });
  let Some((generics, methods)) = found else {
    let message = format!("'derive for {0}' goes in the file of the interface '{0}'", interface.text);
    return Err(problem(interface, message));
  };
  let method = method_of(methods).filter(|method| {
    let plain = !(method.is_async || method.is_generator) && method.generics.is_empty();
    let this = method.parameters.first().is_some_and(|parameter| &*parameter.name.text == "this");
    let makes = method.result.as_ref().is_some_and(|result| &*result.name.text == "Self");
    plain && if method.is_static { makes } else { this }
  });
  let Some(method) = method.filter(|_| generics.is_empty()) else {
    let message = format!(
      "@derive can only write an interface without type parameters, with one method: a plain one with 'this', \
       or a static one that gives 'Self'. '{}' is not so",
      interface.text
    );
    return Err(problem(interface, message));
  };
  let functions: Vec<(&str, &FunctionNode)> = functions_of(items, &interface.text).collect();
  check_parts(interface, method, &functions)?;
  functions.iter().try_for_each(|(part, function)| check_function(method, part, function))
}

/// Each function of a recipe, with its name there.
fn functions_of<'i>(
  items: &'i [Item],
  interface: &'i str,
) -> impl Iterator<Item = (&'i str, &'i FunctionNode)> {
  items.iter().filter_map(move |item| {
    let ItemKind::Function(function) = &item.kind else { return None };
    let part = function.name.text.strip_prefix('@')?.strip_prefix(interface)?.strip_prefix('.')?;
    Some((part, &**function))
  })
}

/// The functions that only make sense with another one.
fn check_parts(interface: &Name, method: &FunctionNode, functions: &[(&str, &FunctionNode)]) -> Result<()> {
  let has = |part: &str| functions.iter().any(|(name, _)| *name == part);
  let pairs: &[(&str, &str)] = match method.is_static {
    true => &[("variant", "part"), ("variant", "no_variant"), ("part", "variant"), ("no_variant", "variant")],
    false => &[("field", "finish"), ("part", "variant")],
  };
  if let Some((part, needed)) = pairs.iter().find(|(part, needed)| has(part) && !has(needed)) {
    return Err(problem(interface, format!("With '{part}', this needs the function '{needed}'")));
  }
  let first = if method.is_static { "field" } else { "finish" };
  if !has(first) && !has("variant") {
    let message = format!("This needs the function '{first}' for structs, or 'variant' for enums");
    return Err(problem(interface, message));
  }
  Ok(())
}

fn check_function(method: &FunctionNode, part: &str, function: &FunctionNode) -> Result<()> {
  let name = &function.name;
  let allowed = if method.is_static { &MAKES } else { &READS };
  let Some((_, given)) = allowed.iter().find(|(known, _)| *known == part) else {
    let known = allowed.map(|(known, _)| known).join(", ");
    return Err(problem(name, format!("Unknown function '{part}'. Here they are {known}")));
  };
  if function.error.is_some() && method.error.is_none() {
    return Err(problem(name, format!("'{}' cannot fail, so '{part}' cannot either", method.name.text)));
  }
  if method.is_static && matches!(part, "field" | "part") && function.generics.len() != 1 {
    let message = format!("'{part}' gives a value of any type. Write it as: fn {part}<T>(...) -> T");
    return Err(problem(name, message));
  }
  let others = method.parameters.iter().filter(|parameter| &*parameter.name.text != "this");
  let others: Vec<&str> = others.map(|parameter| &*parameter.name.text).collect();
  for parameter in function.parameters.iter().filter(|parameter| !parameter.is_note) {
    let text = &*parameter.name.text;
    if given.contains(&text) && others.contains(&text) {
      let message =
        format!("'{text}' is also a parameter of '{}'. Give that one another name", method.name.text);
      return Err(problem(&parameter.name, message));
    }
    if !given.contains(&text) && !others.contains(&text) {
      let known = given.iter().chain(&others).copied().collect::<Vec<_>>().join(", ");
      let message = format!("Nobody gives '{text}' to '{part}'. It can ask for {known}");
      return Err(problem(&parameter.name, message));
    }
  }
  Ok(())
}
