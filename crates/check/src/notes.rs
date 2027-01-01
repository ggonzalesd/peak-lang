//! What each name of a program means, for editors. The checker writes it down
//! where it resolves the name, and only if someone asks.

use std::cell::RefCell;

use peak_bytecode::program::{FindNative, Type, types};
use peak_ir::{FunctionId, VariableId};
use peak_source::Span;
use peak_syntax::ast::{
  Binding, FunctionNode, Item, ItemKind, Module, Name, Script, StatementKind, Text, Tree, TypeItem,
};
use peak_syntax::{Export, find_export};

use crate::functions::bodies::PARAMETER_REASON;
use crate::offers::Offers;
use crate::state::{Checker, Local};
use crate::types::{item_generics, item_name};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meaning {
  Variable,
  Constant,
  Parameter,
  Function,
  Method,
  Field,
  Variant,
  Struct,
  Enum,
  Alias,
  Interface,
  TypeParameter,
  Macro,
  Decorator,
  /// The path of an import.
  Module,
}

/// A name in the source. The one of a declaration has itself as its target.
#[derive(Clone, Debug)]
pub struct Note {
  pub name: Text,
  pub span: Span,
  /// The name in the declaration. None if the language gives it.
  pub target: Option<Span>,
  pub meaning: Meaning,
  /// The type of what has a value, or the parameters and the result of a
  /// method that the language gives.
  pub detail: String,
  /// What has the name in `std/given`, which explains the ones of the language.
  pub owner: &'static str,
}

/// The names of a program, in the order of their files and positions.
#[derive(Debug, Default)]
pub struct Names {
  pub notes: Vec<Note>,
  /// Methods and the ones of the interfaces that they implement.
  pub contracts: Vec<(Span, Span)>,
  /// The variables with a task that can fail.
  pub(crate) tasks: Vec<Name>,
  /// The names of each `let` and `const`, except the exported ones.
  pub(crate) declared: Vec<Name>,
  /// Loops over a generator whose output nobody can read.
  pub(crate) outputs: Vec<Span>,
  /// Each `map` of a list whose function gives no value.
  pub(crate) empty_lists: Vec<Span>,
  /// What can go at `CURSOR`, if the program has it.
  pub offers: Offers,
}

/// Finds what the names of a program mean. What has errors is left out.
pub fn explore(tree: &Tree, find_native: FindNative) -> Names {
  let mut checker = Checker::new(tree, find_native);
  checker.notes = Some(RefCell::default());
  // The errors are for `check`.
  let _ = checker.check_program();
  checker.note_declarations();
  let mut notes = checker.notes.take().map(RefCell::into_inner).unwrap_or_default();
  let place = |span: Span| (span.file, span.offset);
  // A generic function goes before its versions, so its own types stay.
  notes.sort_by_key(|note| (place(note.span), note.target.map(place)));
  notes.dedup_by_key(|note| (place(note.span), note.target.map(place)));
  let contracts = checker.functions.iter().filter(|function| function.origin.is_none());
  let contracts =
    contracts.filter_map(|function| Some((function.node?.name.span, function.contract?.name.span)));
  let contracts = contracts.collect();
  let offers = checker.offers.take();
  let (tasks, declared, outputs) = (checker.fallible_tasks, checker.declared, checker.lost_outputs);
  let empty_lists = checker.empty_lists;
  Names { notes, contracts, tasks, declared, outputs, empty_lists, offers }
}

/// The macro and the function of a name that the compiler writes, such as
/// `#json.list`.
pub(crate) fn macro_part(name: &str) -> Option<(&str, &str)> {
  name.strip_prefix('#')?.rsplit_once('.')
}

/// The name that an item declares, among the ones of a let.
fn declared_name<'i>(item: &'i Item, name: &str) -> Option<&'i Name> {
  match &item.kind {
    ItemKind::Statement(statement) => match &statement.kind {
      StatementKind::Let(declared) => match &declared.binding {
        Binding::One(one) => Some(one),
        several => several.names().into_iter().find(|found| &*found.text == name),
      },
      _ => None,
    },
    _ => item_name(item),
  }
}

fn meaning(item: &Item) -> Meaning {
  match &item.kind {
    ItemKind::Type(TypeItem { is_struct: true, .. }) => Meaning::Struct,
    ItemKind::Type(_) => Meaning::Enum,
    ItemKind::Alias { .. } => Meaning::Alias,
    ItemKind::Interface { .. } => Meaning::Interface,
    ItemKind::Function(_) => Meaning::Function,
    ItemKind::Macro { .. } => Meaning::Macro,
    ItemKind::Decorator { .. } => Meaning::Decorator,
    ItemKind::Import(_) | ItemKind::Impl(_) | ItemKind::Statement(_) | ItemKind::Derive { .. } => {
      Meaning::Variable
    }
  }
}

fn local_meaning(local: &Local) -> Meaning {
  match local.fixed {
    Some("it is a constant") => Meaning::Constant,
    Some(PARAMETER_REASON) => Meaning::Parameter,
    _ => Meaning::Variable,
  }
}

impl<'t> Checker<'t> {
  /// The detail is only made if someone wants the notes.
  pub(crate) fn note(
    &self,
    name: &Name,
    target: Option<Span>,
    meaning: Meaning,
    detail: impl FnOnce() -> String,
  ) {
    // The names of the code of `@derive` are not in the text.
    if let Some(notes) = self.notes.as_ref().filter(|_| !name.text.starts_with('@')) {
      let target = target.filter(|target| target.line > 0);
      // The note of `math.pow` is the one of `pow`.
      let text = name.text.rsplit_once('.').map_or_else(|| name.text.clone(), |(_, last)| last.into());
      notes.borrow_mut().push(Note {
        name: text,
        span: name.span,
        target,
        meaning,
        detail: detail(),
        owner: "",
      });
    }
  }

  pub(crate) fn note_given(
    &self,
    name: &Name,
    owner: &'static str,
    meaning: Meaning,
    detail: impl FnOnce() -> String,
  ) {
    if let Some(notes) = &self.notes {
      let (text, span, detail) = (name.text.clone(), name.span, detail());
      notes.borrow_mut().push(Note { name: text, span, target: None, meaning, detail, owner });
    }
  }

  pub(crate) fn note_local(&self, name: &Name, at: usize) {
    if let Some(local) = self.locals.get(at).filter(|_| self.notes.is_some()) {
      self.note(name, Some(local.declared), local_meaning(local), || self.type_text(local.ty));
    }
  }

  pub(crate) fn note_global(&self, name: &Name, id: VariableId) {
    let variable = &self.variables[id as usize];
    let meaning = if variable.constant { Meaning::Constant } else { Meaning::Variable };
    self.note(name, Some(variable.declared), meaning, || self.type_text(variable.ty));
  }

  pub(crate) fn note_function(&self, name: &Name, id: FunctionId) {
    if self.notes.is_none() {
      return;
    }
    let function = self.function(self.origin_of(id));
    if let Some((written, _)) = macro_part(&name.text) {
      return self.note_macro(
        &Name { text: written.into(), ..name.clone() },
        function.module,
        &function.name,
      );
    }
    let meaning = if function.owner == types::EMPTY { Meaning::Function } else { Meaning::Method };
    self.note(name, function.node.map(|node| node.name.span), meaning, String::new);
  }

  /// The use of a macro, which calls one of its functions.
  fn note_macro(&self, name: &Name, module: Module, function: &str) {
    let Module::File(file) = module else { return };
    let declared = macro_part(function).map_or("", |(declared, _)| declared);
    let items = self.tree.scripts.get(file as usize).into_iter().flat_map(|script| &script.items);
    let found = { items }.find_map(|item| match &item.kind {
      ItemKind::Macro { name, .. } if *name.text == *declared => Some(name.span),
      _ => None,
    });
    self.note(name, found, Meaning::Macro, String::new);
  }

  /// The use of a decorator, such as `@column`.
  fn note_decorator(&self, name: &Name) {
    let imported = self.find_import(&format!("@{}", name.text));
    let (module, wanted) = match imported {
      Some(import) => (import.module, import.name.trim_start_matches('@').to_owned()),
      None => (self.module, name.text.to_string()),
    };
    let Module::File(file) = module else { return };
    let items = self.tree.scripts.get(file as usize).into_iter().flat_map(|script| &script.items);
    let found = { items }.find_map(|item| match &item.kind {
      ItemKind::Decorator { name, .. } if *name.text == *wanted => Some(name.span),
      _ => None,
    });
    self.note(name, found, Meaning::Decorator, String::new);
  }

  /// A struct, an enum, an alias, an interface or a type parameter. Other
  /// names have no note.
  pub(crate) fn note_type(&self, name: &Name) {
    if self.notes.is_none() {
      return;
    }
    if let Some(entry) = self.scope.iter().find(|entry| entry.name == name.text) {
      return self.note(name, Some(entry.declared), Meaning::TypeParameter, String::new);
    }
    let (home, text) = self.home_of(&name.text);
    let found = [home, self.prelude()].into_iter().find_map(|module| self.type_item(module, &text));
    if let Some(item) = found {
      self.note(name, item_name(item).map(|name| name.span), meaning(item), String::new);
    }
  }

  fn type_item(&self, module: Module, name: &str) -> Option<&'t Item> {
    let Module::File(file) = module else { return None };
    let tree = self.tree;
    tree.scripts.get(file as usize)?.items.iter().find(|item| {
      let types =
        matches!(item.kind, ItemKind::Type(_) | ItemKind::Alias { .. } | ItemKind::Interface { .. });
      types && item_name(item).is_some_and(|found| &*found.text == name)
    })
  }

  pub(crate) fn note_member(&self, name: &Name, ty: Type, index: usize) {
    if self.notes.is_none() {
      return;
    }
    let layout = self.layout(ty);
    if let Some(mock) = self.mocks.iter().find(|mock| mock.ty == layout) {
      let method = self.declared_methods(mock.interface).iter().find(|method| method.name.text == name.text);
      return self.note(name, method.map(|method| method.name.span), Meaning::Method, String::new);
    }
    let owner = self.definition(layout);
    let item = owner.name.as_deref().and_then(|text| self.type_item(owner.module, text));
    let declared = match item.map(|item| &item.kind) {
      Some(ItemKind::Type(source)) => source.members.iter().find(|member| member.name.text == name.text),
      _ => None,
    };
    let meaning = if self.is_enum(ty) { Meaning::Variant } else { Meaning::Field };
    self.note(name, declared.map(|member| member.name.span), meaning, || {
      self.members(ty).get(index).map_or_else(String::new, |member| match &member.parts[..] {
        [] if member.payload == types::EMPTY => String::new(),
        [] => self.type_text(member.payload),
        parts => parts.iter().map(|&part| self.type_text(part)).collect::<Vec<_>>().join(", "),
      })
    });
  }

  /// Names that nobody has to resolve to check the program.
  fn note_declarations(&mut self) {
    self.scope = Default::default();
    for function in &self.functions {
      let Some(node) = function.node.filter(|_| function.origin.is_none()) else { continue };
      for (parameter, &ty) in node.parameters.iter().zip(&function.parameters) {
        let name = &parameter.name;
        self.note(name, Some(name.span), Meaning::Parameter, || self.type_text(ty));
      }
    }
    let tree = self.tree;
    for (module, script) in tree.scripts.iter().enumerate() {
      self.module = Module::File(module as u32);
      for item in &script.items {
        self.note_item(item);
      }
    }
  }

  fn note_item(&self, item: &'t Item) {
    for parameter in item_generics(item) {
      let name = &parameter.name;
      self.note(name, Some(name.span), Meaning::TypeParameter, String::new);
    }
    let own = |name: &Name, meaning| self.note(name, Some(name.span), meaning, String::new);
    match &item.kind {
      ItemKind::Type(source) => {
        own(&source.name, meaning(item));
        let member = if source.is_struct { Meaning::Field } else { Meaning::Variant };
        source.members.iter().for_each(|found| own(&found.name, member));
        let notes = source.members.iter().flat_map(|member| &member.notes).chain(&source.notes);
        notes.for_each(|note| self.note_decorator(&note.name));
      }
      ItemKind::Alias { name, .. } => own(name, Meaning::Alias),
      ItemKind::Macro { name, .. } => own(name, Meaning::Macro),
      ItemKind::Derive { interface } => self.note_type(interface),
      ItemKind::Decorator { name, .. } => own(name, Meaning::Decorator),
      ItemKind::Interface { name, methods, .. } => {
        own(name, Meaning::Interface);
        methods.iter().for_each(|method| own(&method.name, Meaning::Method));
      }
      ItemKind::Function(function) => self.note_function_item(function),
      ItemKind::Impl(source) => self.note_type(&source.target),
      ItemKind::Import(import) => {
        if let Module::File(file) = import.module {
          let script = self.tree.scripts.get(file as usize);
          for name in std::iter::once(&import.path).chain(&import.space) {
            self.note(name, script.and_then(script_start), Meaning::Module, String::new);
          }
          for imported in &import.names {
            self.note_import(file, &imported.name, &imported.local);
          }
        }
      }
      ItemKind::Statement(_) => {}
    }
  }

  fn note_function_item(&self, function: &FunctionNode) {
    let meaning = if function.owner.is_some() { Meaning::Method } else { Meaning::Function };
    self.note(&function.name, Some(function.name.span), meaning, String::new);
    if let Some(owner) = &function.owner {
      self.note_type(owner);
    }
  }

  /// The name that an import takes and the one that it gives to it.
  fn note_import(&self, module: u32, name: &Name, local: &Name) {
    for shown in [name, local] {
      self.note_export(module, &name.text, shown);
    }
  }

  /// Something that a module exports, with the name that it has in the text.
  pub(crate) fn note_export(&self, module: u32, name: &str, shown: &Name) {
    let Export::Found(found) = find_export(self.tree, module, name) else { return };
    let Some(declared) = declared_name(found.item, &found.name) else { return };
    let (mut meaning, mut detail) = (meaning(found.item), String::new());
    if meaning == Meaning::Variable
      && let Some(variable) = self.variables.iter().find(|variable| variable.declared == declared.span)
    {
      meaning = if variable.constant { Meaning::Constant } else { Meaning::Variable };
      detail = self.type_text(variable.ty);
    }
    self.note(shown, Some(declared.span), meaning, || detail);
  }
}

/// Any place in the file of a script. An empty one has nothing to go to.
fn script_start(script: &Script) -> Option<Span> {
  let file = script.items.first()?.start.file;
  Some(Span { line: 1, column: 1, file, ..Span::default() })
}
