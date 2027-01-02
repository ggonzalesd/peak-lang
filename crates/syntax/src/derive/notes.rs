//! The decorators of a type. Each use becomes a constant before its type, such
//! as `const @User.id.0 = @column(@User.id, primary: true);`, so its function
//! runs once. The constant `@User.id` is the place where it was put.

use std::cell::{Cell, RefCell};

use peak_source::{Diagnostic, Span};

use super::places::{WantedType, place_type, replace, wanted_type};
use super::{Derives, PartCall, Recipe, call_of, expression, imports_of, list, named, text, variable};
use crate::ast::{
  Binding, Expr, ExprKind, FieldValue, FunctionNode, Item, ItemKind, Let, Member, Module, Name, Note,
  Parameter, Statement, StatementKind, Text, Transfer, TypeItem, TypeKind, TypeNode,
};
use crate::error;
use crate::modules::{Export, Found, find_export};
use crate::parser::WHERE;

/// The module with the types of the places.
const PLACES: &str = "std/derive";

/// The function of a decorator.
pub(crate) fn decorator_name(name: &str) -> Text {
  format!("@{name}").into()
}

/// Which decorator it is, whatever each file calls it. Without a module, it is
/// of this file.
pub(super) type DecoratorId = (Option<u32>, Text);

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Place {
  Field,
  Variant,
  Type,
}

impl Place {
  fn name(self) -> &'static str {
    match self {
      Self::Field => "Field",
      Self::Variant => "Variant",
      Self::Type => "Type",
    }
  }

  fn text(self) -> &'static str {
    match self {
      Self::Field => "a field",
      Self::Variant => "a variant",
      Self::Type => "a type",
    }
  }
}

/// The use of a decorator.
pub(super) struct Used<'a> {
  note: &'a Note,
  id: DecoratorId,
  /// None for the ones of the whole type.
  member: Option<&'a Member>,
  constant: Text,
  /// The type that the first recipe wants for its value, if it depends on the
  /// one of the place.
  wanted: RefCell<Option<WantedType>>,
  read: Cell<bool>,
}

/// What the derives of one type need from its decorators.
pub(super) struct Notes<'a> {
  owner: &'a str,
  pub used: Vec<Used<'a>>,
  /// The fields that a recipe reads as a `Field`.
  fields: RefCell<Vec<Text>>,
  pub problems: RefCell<Vec<Diagnostic>>,
}

fn member_constant(owner: &str, member: Option<&Member>) -> Text {
  match member {
    Some(member) => format!("@{owner}.{}", member.name.text).into(),
    None => format!("@{owner}").into(),
  }
}

fn same_member(one: Option<&Member>, other: Option<&Member>) -> bool {
  match (one, other) {
    (Some(one), Some(other)) => std::ptr::eq(one, other),
    (None, None) => true,
    _ => false,
  }
}

/// The value of a parameter such as `@column: Column`.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Wanted {
  One,
  Optional,
  Several,
}

fn is_list(ty: &TypeNode) -> bool {
  match &ty.kind {
    TypeKind::Readonly(inner) => is_list(inner),
    kind => matches!(kind, TypeKind::List { .. }),
  }
}

pub(super) fn wanted(parameter: &Parameter) -> Wanted {
  match parameter.ty.as_ref() {
    Some(ty) if is_list(ty) => Wanted::Several,
    Some(ty) if &*ty.name.text == "Option" => Wanted::Optional,
    _ => Wanted::One,
  }
}

impl<'a> Notes<'a> {
  fn report(&self, span: Span, message: String) {
    self.problems.borrow_mut().push(*error(span, "C332", message));
  }

  /// `field: Field`.
  pub(super) fn field(&self, call: &PartCall<'_>) -> Expr {
    let constant = member_constant(self.owner, call.member);
    let mut fields = self.fields.borrow_mut();
    if !fields.contains(&constant) {
      fields.push(constant.clone());
    }
    variable(&constant, call.span)
  }

  /// What a parameter such as `@column: Option<Column>` receives.
  pub(super) fn value(&self, recipe: &Recipe<'_>, call: &PartCall<'_>, parameter: &Parameter) -> Expr {
    let span = call.span;
    let id = recipe.decorators.get(&parameter.name.text);
    let found: Vec<&Used<'_>> =
      self.used.iter().filter(|used| Some(&used.id) == id && same_member(used.member, call.member)).collect();
    for used in &found {
      used.read.set(true);
      let mut kept = used.wanted.borrow_mut();
      if kept.is_none() {
        *kept = wanted_type(recipe, call, parameter);
      }
    }
    let mut values = found.iter().map(|used| variable(&used.constant, span));
    let name = &parameter.name.text;
    let wanted = wanted(parameter);
    if wanted != Wanted::Several
      && let Some(second) = found.get(1)
    {
      let message = format!("The 'derive for {}' reads only one '@{name}' here", recipe.local);
      self.report(second.note.name.span, message);
    }
    match (wanted, values.next()) {
      (Wanted::Several, first) => list(first.into_iter().chain(values).collect(), span),
      (Wanted::Optional, Some(value)) => call_of(variable("Some", span), vec![value], span),
      (Wanted::Optional, None) => variable("None", span),
      (Wanted::One, Some(value)) => value,
      (Wanted::One, None) => {
        let place = call.member.map_or(self.owner, |member| &*member.name.text);
        if id.is_some() {
          let message = format!("'{place}' needs a '@{name}' for the 'derive for {}'", recipe.local);
          self.report(call.member.map_or(span, |member| member.name.span), message);
        }
        variable("None", span)
      }
    }
  }

  pub(super) fn reject_unread(&self) {
    for used in self.used.iter().filter(|used| !used.read.get()) {
      let name = &used.note.name;
      self.report(name.span, format!("No @derive of '{}' reads '@{}'", self.owner, name.text));
    }
  }
}

impl<'a> Derives<'a> {
  fn items(&self, home: Option<u32>) -> &'a [Item] {
    let script = home.map_or(Some(self.script), |home| self.tree.scripts.get(home as usize));
    script.map(|script| &script.items[..]).unwrap_or_default()
  }

  /// A decorator as one file calls it, with its place. None if its import
  /// already has an error.
  fn decorator(&self, home: Option<u32>, name: &str) -> Result<Option<(DecoratorId, Place)>, String> {
    let of = |item: &'a Item| match &item.kind {
      ItemKind::Decorator { name, place } => Some((name, place)),
      _ => None,
    };
    let own = self.items(home).iter().filter_map(of).find(|(own, _)| &*own.text == name);
    let (home, name, place) = if let Some((own, place)) = own {
      (home, own.text.clone(), place)
    } else {
      let script = home.map_or(Some(self.script), |home| self.tree.scripts.get(home as usize));
      let found = script.and_then(|script| imports_of(script).find(|(_, found)| &*found.local.text == name));
      let Some((import, found)) = found else { return Err(format!("Unknown decorator '@{name}'")) };
      let wrong = || format!("'{name}' is not a decorator");
      let Module::File(module) = import.module else { return Err(wrong()) };
      match find_export(self.tree, module, &found.name.text) {
        Export::Found(Found { item, module: Module::File(home), name }) => {
          let (_, place) = of(item).ok_or_else(wrong)?;
          (Some(home), name, place)
        }
        Export::Found(_) => return Err(wrong()),
        Export::Missing { .. } => return Ok(None),
      }
    };
    Ok(self.place(home, &place.name.text).map(|place| ((home, name), place)))
  }

  /// The type of `this` in a decorator.
  fn place(&self, home: Option<u32>, name: &str) -> Option<Place> {
    let (Module::File(module), name) = self.origin(home, name)? else { return None };
    let library = self.tree.scripts.get(module as usize)?.library.as_deref();
    [Place::Field, Place::Variant, Place::Type]
      .into_iter()
      .find(|place| library == Some(PLACES) && place.name() == &*name)
  }

  /// The decorators that the functions of a recipe ask for.
  pub(super) fn asked(
    &self,
    home: Option<u32>,
    functions: impl Iterator<Item = &'a FunctionNode>,
  ) -> Vec<(Text, DecoratorId)> {
    let notes = functions.flat_map(|function| &function.parameters).filter(|parameter| parameter.is_note);
    let found = notes.filter_map(|parameter| {
      let name = &parameter.name.text;
      Some((name.clone(), self.decorator(home, name).ok()??.0))
    });
    found.collect()
  }

  pub(super) fn notes(&self, definition: &'a TypeItem) -> Notes<'a> {
    let owner = &*definition.name.text;
    let mut notes =
      Notes { owner, used: Vec::new(), fields: RefCell::new(Vec::new()), problems: RefCell::new(Vec::new()) };
    let inside = if definition.is_struct { Place::Field } else { Place::Variant };
    let whole = definition.notes.iter().map(|note| (None, note, Place::Type));
    let members = definition.members.iter();
    let members =
      members.flat_map(|member| member.notes.iter().map(move |note| (Some(member), note, inside)));
    for (index, (member, note, here)) in whole.chain(members).enumerate() {
      match self.decorator(None, &note.name.text) {
        Ok(Some((id, place))) if place == here => {
          let constant = format!("{}.{index}", member_constant(owner, member)).into();
          notes.used.push(Used {
            note,
            id,
            member,
            constant,
            wanted: RefCell::new(None),
            read: Cell::new(false),
          });
        }
        Ok(Some((_, place))) => {
          let message = format!("'@{}' is for {}, not for {}", note.name.text, place.text(), here.text());
          notes.report(note.name.span, message);
        }
        Ok(None) => {}
        Err(message) => notes.report(note.name.span, message),
      }
    }
    notes
  }

  /// The constants that the code of the derives uses.
  pub(super) fn constants(&mut self, definition: &TypeItem, notes: &Notes<'_>) -> Vec<Item> {
    let fields = notes.fields.borrow();
    let mut items = Vec::new();
    for member in std::iter::once(None).chain(definition.members.iter().map(Some)) {
      let place = member_constant(notes.owner, member);
      let used = notes.used.iter().filter(|used| used.read.get());
      let used: Vec<_> = used.filter(|used| same_member(used.member, member)).collect();
      if used.is_empty() && !fields.contains(&place) {
        continue;
      }
      let span = member.map_or(definition.name.span, |member| member.name.span);
      items.push(constant(&place, None, self.place_value(definition, member, span), span));
      for used in used {
        let note = used.note;
        let at = Name { text: decorator_name(&note.name.text), ..note.name.clone() };
        let callee = expression(ExprKind::Name { name: at, ty: None }, note.name.span);
        let arguments = std::iter::once(variable(&place, span)).chain(note.arguments.iter().cloned());
        let mut value = call_of(callee, arguments.collect(), note.name.span);
        (value.close, value.after) = (note.close, note.after);
        let wanted = used.wanted.borrow_mut().take().zip(place_type(definition, member));
        let ty = wanted.map(|(wanted, place)| {
          let mut ty = self.borrow(&wanted.ty, wanted.home, note.name.span);
          replace(&mut ty, &wanted.generic, &place);
          ty
        });
        items.push(constant(&used.constant, ty, value, note.name.span));
      }
    }
    items
  }

  /// `Field { name: "id", type_name: "int", ... }`.
  fn place_value(&mut self, definition: &TypeItem, member: Option<&Member>, span: Span) -> Expr {
    let truth = |value| expression(ExprKind::Boolean(value), span);
    let (place, fields) = match member {
      None => (
        Place::Type,
        vec![("name", text(&definition.name.text, span)), ("is_enum", truth(!definition.is_struct))],
      ),
      Some(member) if definition.is_struct => (
        Place::Field,
        vec![
          ("name", text(super::label(member), span)),
          ("type_name", text(&member.written, span)),
          ("is_readonly", truth(member.readonly)),
          ("is_private", truth(member.is_private)),
        ],
      ),
      Some(member) => (
        Place::Variant,
        vec![
          ("name", text(super::label(member), span)),
          ("count", super::number(member.payload.len(), span)),
        ],
      ),
    };
    let local = Text::from(format!("@derive.{}", place.name()));
    let home = self.tree.scripts.iter().position(|script| script.library.as_deref() == Some(PLACES));
    if let Some(home) = home {
      self.imports.insert(local.clone(), (Module::File(home as u32), place.name().into()));
    }
    let fields = fields.into_iter().map(|(name, value)| FieldValue { name: named(name, span), value });
    let name = Some(named(&local, span));
    expression(
      ExprKind::Struct { is_record: false, name, ty: None, spread: None, fields: fields.collect() },
      span,
    )
  }

  /// What this file declares wrong: the place of a decorator, or a parameter
  /// of a recipe that asks for one.
  pub(super) fn check_declarations(&self, problems: &mut Vec<Diagnostic>) {
    for item in &self.script.items {
      match &item.kind {
        ItemKind::Decorator { place, .. } if self.place(None, &place.name.text).is_none() => {
          problems.push(*error(place.name.span, "C366", WHERE));
        }
        ItemKind::Function(function) => {
          for parameter in function.parameters.iter().filter(|parameter| parameter.is_note) {
            if let Err(message) = self.check_asked(function, parameter) {
              problems.push(*error(parameter.name.span, "C365", message));
            }
          }
        }
        _ => {}
      }
    }
  }

  fn check_asked(&self, function: &FunctionNode, parameter: &Parameter) -> Result<(), String> {
    let name = &parameter.name.text;
    let Some((_, place)) = self.decorator(None, name)? else { return Ok(()) };
    let part = function.name.text.rsplit_once('.').map_or("", |(_, part)| part);
    let here = match part {
      "field" => Place::Field,
      "part" | "variant" => Place::Variant,
      _ => Place::Type,
    };
    if here == place {
      return Ok(());
    }
    Err(format!("'{part}' sees {}, and '@{name}' is for {}", here.text(), place.text()))
  }
}

fn constant(name: &str, ty: Option<TypeNode>, value: Expr, span: Span) -> Item {
  let binding = Binding::One(named(name, span));
  let value = Transfer::Value(value);
  let kind = StatementKind::Let(Let { binding, constant: true, exported: false, ty, value });
  Item { start: span, exported: false, kind: ItemKind::Statement(Statement { start: span, kind }) }
}
