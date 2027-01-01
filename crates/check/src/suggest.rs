//! Finds the name that the program probably wanted to write.

use peak_bytecode::number;
use peak_bytecode::program::{Type, types};
use peak_source::{Diagnostic, Span};
use peak_syntax::ast::{ItemKind, Module, Name};
use peak_syntax::foreign;

use crate::base::error;
use crate::notes::macro_part;
use crate::offers::Place;
use crate::state::{Checker, Kind};
use crate::types::item_name;

/// How many letters have to change, counting two swapped ones as one change.
fn distance(from: &str, to: &str) -> usize {
  let from: Vec<char> = from.chars().collect();
  let to: Vec<char> = to.chars().collect();
  let mut before = Vec::new();
  let mut last: Vec<usize> = (0..=to.len()).collect();
  for (i, a) in from.iter().enumerate() {
    let mut row = vec![i + 1];
    for (j, b) in to.iter().enumerate() {
      let changed = last[j] + usize::from(!a.eq_ignore_ascii_case(b));
      let mut best = changed.min(last[j + 1] + 1).min(row[j] + 1);
      if i > 0 && j > 0 && *a == to[j - 1] && from[i - 1] == *b {
        let swapped: &Vec<usize> = &before;
        best = best.min(swapped[j - 1] + 1);
      }
      row.push(best);
    }
    before = std::mem::replace(&mut last, row);
  }
  last.last().copied().unwrap_or(0)
}

/// The end of a message, with the most similar name. Empty if none is.
pub(crate) fn did_you_mean<'n>(name: &str, known: impl IntoIterator<Item = &'n str>) -> String {
  let limit = match name.chars().count() {
    0..=2 => 0,
    length => length.div_ceil(4),
  };
  let plain = |name: &str| name.replace('_', "").to_ascii_lowercase();
  let wanted = plain(name);
  let similar = known.into_iter().filter(|other| !other.is_empty() && *other != name);
  let found = similar.map(|other| match plain(other) == wanted {
    // As in `indexOf`.
    true => (0, other),
    false => (distance(name, other), other),
  });
  let found = found.min();
  match found.filter(|(changes, _)| *changes <= limit) {
    Some((_, other)) => format!(". Did you mean '{other}'?"),
    None => String::new(),
  }
}

/// The same for a method, which can have another name in other languages.
pub(crate) fn similar_to<'n>(name: &str, known: impl IntoIterator<Item = &'n str>) -> String {
  if let Some(advice) = foreign::method(name) {
    return format!(". {advice}");
  }
  let known: Vec<&str> = known.into_iter().collect();
  match foreign::methods(name).iter().find(|other| known.contains(other)) {
    Some(other) => format!(". Use '{other}'"),
    None => did_you_mean(name, known),
  }
}

/// The name of an import that is a macro, and not one of its functions.
fn macro_name(local: &str) -> Option<&str> {
  local.strip_prefix('#').filter(|_| macro_part(local).is_none())
}

impl<'t> Checker<'t> {
  fn imported_names(&self) -> impl Iterator<Item = &str> {
    let file = match self.module {
      Module::File(file) => self.imports.get(file as usize),
      Module::Builtin => None,
    };
    file.into_iter().flatten().map(|import| &*import.local).filter(|name| !name.starts_with('#'))
  }

  fn variable_names(&self) -> impl Iterator<Item = &str> {
    let locals = self.locals.iter().filter(|local| local.module == self.module).map(|local| &*local.name);
    let inside = self.active.is_some();
    let globals = self.variables.iter().filter(move |variable| inside && variable.module == self.module);
    locals.chain(globals.map(|variable| &*variable.name)).chain(["console"])
  }

  /// A module is not a value.
  fn whole_module(&self, name: &Name) -> Option<Box<Diagnostic>> {
    let message = format!("'{0}' is a module. Use one of its names, as in '{0}.name'", name.text);
    self.is_space(&name.text).then(|| error(name.span, "C001", message))
  }

  pub(crate) fn unknown_variable(&self, name: &Name) -> Box<Diagnostic> {
    if self.at_cursor(name) {
      self.offer_values(Place::Variable);
    }
    if let Some(problem) = self.whole_module(name) {
      return problem;
    }
    let hint = match foreign::value(&name.text) {
      Some(advice) => format!(". {advice}"),
      None => did_you_mean(&name.text, self.variable_names()),
    };
    error(name.span, "C001", format!("Unknown variable '{}'{hint}", name.text))
  }

  /// A name that starts an expression.
  pub(crate) fn unknown_value(&self, name: &Name, called: bool) -> Box<Diagnostic> {
    if self.at_cursor(name) {
      self.offer_values(Place::Value);
    }
    if let Some(problem) = self.whole_module(name) {
      return problem;
    }
    if let Some((written, _)) = macro_part(&name.text) {
      return self.unknown_macro(name.span, written);
    }
    let functions = self
      .functions
      .iter()
      .filter(|function| function.owner == types::EMPTY && function.module == self.module)
      .filter(|function| function.node.is_some_and(|node| !node.is_default))
      .map(|function| &*function.name)
      .filter(|name| !name.starts_with('#'));
    let known = self.variable_names().chain(functions).chain(self.imported_names());
    let hint = match foreign::value(&name.text) {
      Some(advice) => format!(". {advice}"),
      None => did_you_mean(&name.text, known.chain(self.type_names())),
    };
    let what = if called { "function" } else { "variable" };
    error(name.span, "C001", format!("Unknown {what} '{}'{hint}", name.text))
  }

  fn unknown_macro(&self, span: Span, name: &str) -> Box<Diagnostic> {
    let Module::File(file) = self.module else { return error(span, "C001", "Unknown macro") };
    let imports = self.imports.get(file as usize).into_iter().flatten();
    let imported = imports.filter_map(|import| macro_name(&import.local));
    let items = self.tree.scripts.get(file as usize).into_iter().flat_map(|script| &script.items);
    let own = items.filter(|item| matches!(item.kind, ItemKind::Macro { .. })).filter_map(item_name);
    let hint = did_you_mean(name, imported.chain(own.map(|name| &*name.text)));
    error(span, "C001", format!("Unknown macro '{name}'{hint}"))
  }

  fn type_names(&self) -> impl Iterator<Item = &str> {
    let file = match self.module {
      Module::File(file) => self.tree.scripts.get(file as usize),
      Module::Builtin => None,
    };
    let items = file.into_iter().flat_map(|script| &script.items);
    items.filter_map(item_name).map(|name| &*name.text).filter(|name| !name.starts_with('#'))
  }

  pub(crate) fn unknown_type(&self, name: &Name) -> Box<Diagnostic> {
    if self.at_cursor(name) {
      self.offer_types();
    }
    const BASIC: [&str; 6] = ["string", "bool", "void", "Option", "Result", "Task"];
    let numbers =
      ["int", "float", "char", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "decimal"];
    let numbers = numbers.into_iter().filter(|name| number::from_name(name) != types::EMPTY);
    let parameters = self.scope.iter().map(|entry| &*entry.name);
    let known = BASIC.into_iter().chain(numbers).chain(parameters);
    let hint = match foreign::type_name(&name.text) {
      Some(advice) => format!(". {advice}"),
      None => did_you_mean(&name.text, known.chain(self.type_names()).chain(self.imported_names())),
    };
    let message = match self.target.is_some_and(|outer| outer != name.span) && hint.is_empty() {
      true => format!("'{0}' is not a type. Declare it, as in impl<{0}>", name.text),
      false => format!("Unknown type '{}'{hint}", name.text),
    };
    error(name.span, "C213", message)
  }

  /// The end of the message for a field or a variant that does not exist.
  pub(crate) fn similar_member(&self, ty: Type, name: &str) -> String {
    did_you_mean(name, self.members(ty).iter().filter_map(|member| member.name.as_deref()))
  }

  /// The end of the message for a method that does not exist.
  pub(crate) fn similar_method(&self, owner: Type, name: &str) -> String {
    let methods = (0..self.next_function())
      .filter(|&id| match self.has_kind(owner, Kind::Parameter) {
        true => self.function(id).owner == owner,
        false => self.method_from(id, owner).is_some(),
      })
      .filter(|&id| self.function(id).node.is_some_and(|node| !node.is_default))
      .map(|id| &*self.function(id).name);
    similar_to(name, methods)
  }
}

#[cfg(test)]
mod tests {
  use super::{did_you_mean, distance};

  #[test]
  fn distances_count_changes() {
    assert_eq!(distance("user", "user"), 0);
    assert_eq!(distance("usr", "user"), 1);
    assert_eq!(distance("suer", "user"), 1);
    assert_eq!(distance("User", "user"), 0);
    assert_eq!(distance("", "abc"), 3);
  }

  #[test]
  fn only_similar_names_are_suggested() {
    let known = ["find_user", "find_all", "total"];
    assert_eq!(did_you_mean("find_usr", known), ". Did you mean 'find_user'?");
    assert_eq!(did_you_mean("missing", known), "");
    assert_eq!(did_you_mean("x", ["y"]), "");
  }
}
