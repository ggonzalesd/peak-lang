//! Writes the impls of `@derive`, as a program could write them by hand. The
//! functions of `derive for` do the work, and this only calls them for each
//! field or variant. The names that start with `@` cannot be in a program.

mod notes;
mod places;

use std::collections::HashMap;
use std::rc::Rc;

use peak_source::{Diagnostic, Span};

use crate::ast::{
  Arm, Body, Condition, Conditional, Expr, ExprKind, FieldValue, FunctionNode, Impl, Import, ImportedName,
  Item, ItemKind, Member, Module, Name, Parameter, PartPattern, Pattern, PatternKind, Script, Statement,
  StatementKind, Text, Transfer, Tree, TypeItem, TypeKind, TypeNode, TypeParameter,
};
use crate::error;
use crate::modules::{Export, Found, declares, find_export};
pub(crate) use notes::decorator_name;
use notes::{DecoratorId, Notes};

/// The name of a function of a recipe, such as `@Encode.field`.
pub(crate) fn recipe_name(interface: &str, part: &str) -> Text {
  format!("@{interface}.{part}").into()
}

/// The only method that an impl has to write.
pub(crate) fn method_of(methods: &[Rc<FunctionNode>]) -> Option<&FunctionNode> {
  let mut required = methods.iter().filter(|method| method.is_required);
  required.next().filter(|_| required.next().is_none()).map(|method| &**method)
}

fn named(text: &str, span: Span) -> Name {
  Name { text: Text::from(text), span, after: span }
}

fn expression(kind: ExprKind, span: Span) -> Expr {
  Expr { start: span, mark: span, after: span, close: span, end: 0, kind }
}

fn variable(name: &str, span: Span) -> Expr {
  expression(ExprKind::Name { name: named(name, span), ty: None }, span)
}

fn text(value: &str, span: Span) -> Expr {
  expression(ExprKind::Text(Text::from(value)), span)
}

fn number(value: usize, span: Span) -> Expr {
  expression(ExprKind::Integer { number: value as u64, negative: false }, span)
}

fn member(left: Expr, name: &str, span: Span) -> Expr {
  expression(ExprKind::Member { left: Box::new(left), name: named(name, span), ty: None }, span)
}

fn list(values: Vec<Expr>, span: Span) -> Expr {
  expression(ExprKind::List(values), span)
}

fn call_of(left: Expr, arguments: Vec<Expr>, span: Span) -> Expr {
  expression(ExprKind::Call { left: Box::new(left), arguments }, span)
}

fn statement(kind: StatementKind, span: Span) -> Statement {
  Statement { start: span, kind }
}

fn returns(value: Expr, span: Span) -> Statement {
  statement(StatementKind::Return(Some(Transfer::Value(value))), span)
}

fn label(member: &Member) -> &str {
  member.label.as_deref().unwrap_or(&member.name.text)
}

/// A recipe, seen from the file that uses it.
struct Recipe<'a> {
  /// The interface as this file calls it.
  local: &'a str,
  interface: Text,
  items: &'a [Item],
  /// None if it is this same file.
  home: Option<u32>,
  method: &'a FunctionNode,
  /// The ones that its functions ask for, by the name of the parameter.
  decorators: HashMap<Text, DecoratorId>,
}

/// How the written method calls its parameters.
fn parameter_name(name: &str) -> Text {
  if name == "this" { name.into() } else { format!("@{name}").into() }
}

/// The recipes that a file uses, and what it has to import for them.
struct Derives<'a> {
  tree: &'a Tree,
  script: &'a Script,
  imports: HashMap<Text, (Module, Text)>,
}

/// A type and the place where `@derive` names the interface.
struct Target<'a> {
  definition: &'a TypeItem,
  span: Span,
  notes: &'a Notes<'a>,
}

impl<'a> Recipe<'a> {
  fn part(&self, part: &str) -> Option<&'a FunctionNode> {
    let wanted = recipe_name(&self.interface, part);
    self.items.iter().find_map(|item| match &item.kind {
      ItemKind::Function(function) if function.name.text == wanted => Some(&**function),
      _ => None,
    })
  }

  /// Calls a function with what its parameters ask for. The others are the ones
  /// of the method.
  fn call(&self, target: &Target<'_>, call: PartCall<'_>, given: Vec<(&str, Expr)>) -> Option<Expr> {
    let function = self.part(call.part)?;
    let span = call.span;
    let mut given = given;
    given.push(("owner", text(&target.definition.name.text, span)));
    let arguments = function.parameters.iter().map(|parameter| {
      if parameter.is_note {
        return target.notes.value(self, &call, parameter);
      }
      if call.part == "field" && &*parameter.name.text == "field" {
        return target.notes.field(&call);
      }
      let at = given.iter().position(|(name, _)| *name == &*parameter.name.text);
      at.map_or_else(|| variable(&parameter_name(&parameter.name.text), span), |at| given.swap_remove(at).1)
    });
    let arguments = arguments.collect();
    let name = named(&recipe_name(self.local, call.part), span);
    let ty = call.ty.clone().map(|ty| {
      let kind = TypeKind::Name { arguments: vec![ty] };
      Box::new(TypeNode { name: name.clone(), kind, frozen: Vec::new() })
    });
    let result = call_of(expression(ExprKind::Name { name, ty }, span), arguments, span);
    Some(match function.error {
      Some(_) => expression(ExprKind::Propagate { left: Box::new(result) }, span),
      None => result,
    })
  }

  /// `return finish([field("name", this.name), ...]);`
  fn read_struct(&self, target: &Target<'_>) -> Option<Vec<Statement>> {
    let span = target.span;
    let mut given = vec![("value", variable("this", span))];
    if self.part("field").is_some() {
      let fields = target.definition.members.iter().map(|field| {
        let at = field.name.span;
        let value = member(variable("this", span), &field.name.text, at);
        self.call(
          target,
          PartCall::new("field", field),
          vec![("name", text(label(field), at)), ("value", value)],
        )
      });
      given.push(("fields", list(fields.collect::<Option<_>>()?, span)));
    }
    Some(vec![returns(self.call(target, PartCall::whole("finish", span), given)?, span)])
  }

  /// `.B(v0, v1) => variant("B", [part(v0), part(v1)])`
  fn read_variant(&self, target: &Target<'_>, variant: &Member) -> Option<Arm> {
    let at = variant.name.span;
    let count = variant.payload.len();
    let names: Vec<String> = (0..count).map(|index| format!("@{index}")).collect();
    let mut given = vec![("name", text(label(variant), at))];
    if self.part("part").is_some() {
      let parts = names.iter().enumerate().map(|(index, name)| {
        let mut given = position(variant, index, at);
        given.push(("value", variable(name, at)));
        self.call(target, PartCall::new("part", variant), given)
      });
      given.push(("parts", list(parts.collect::<Option<_>>()?, at)));
    }
    let result = self.call(target, PartCall::new("variant", variant), given)?;
    let bindings = names.iter().map(|name| PartPattern::Name(named(name, at))).collect();
    let kind = PatternKind::Variant { qualifier: None, variant: variant.name.clone(), bindings, open: at };
    let body = Body { start: at, close: at, statements: Vec::new(), value: Some(Box::new(result)) };
    Some(Arm { pattern: Pattern { start: at, kind }, body: Rc::new(body) })
  }

  /// `return match this { .A => variant("A", []), ... };`
  fn read_enum(&self, target: &Target<'_>) -> Option<Vec<Statement>> {
    let span = target.span;
    let arms = target.definition.members.iter().map(|variant| self.read_variant(target, variant));
    let arms = arms.collect::<Option<_>>()?;
    let value = Box::new(variable("this", span));
    Some(vec![returns(expression(ExprKind::Match { value, arms }, span), span)])
  }

  /// `return Self { name: field<string>(data, "name")?, ... };`
  fn make_struct(&self, target: &Target<'_>) -> Option<Vec<Statement>> {
    let span = target.span;
    let fields = target.definition.members.iter().map(|field| {
      let at = field.name.span;
      let call = PartCall { ty: field.ty.clone(), ..PartCall::new("field", field) };
      let value = self.call(target, call, vec![("name", text(label(field), at))])?;
      Some(FieldValue { name: field.name.clone(), value })
    });
    let fields = fields.collect::<Option<_>>()?;
    let kind =
      ExprKind::Struct { is_record: false, name: Some(named("Self", span)), ty: None, spread: None, fields };
    Some(vec![returns(expression(kind, span), span)])
  }

  /// `if variant(data, "B") { return Self.B(part<int>(data, "B", 0, 1)?); }` and
  /// so on.
  fn make_enum(&self, target: &Target<'_>) -> Option<Vec<Statement>> {
    let span = target.span;
    let mut statements = Vec::with_capacity(target.definition.members.len() + 1);
    let mut names = Vec::with_capacity(target.definition.members.len());
    for variant in &target.definition.members {
      let at = variant.name.span;
      names.push(text(label(variant), at));
      let mut value = member(variable("Self", at), &variant.name.text, at);
      if !variant.payload.is_empty() {
        let parts = variant.payload.iter().enumerate().map(|(index, ty)| {
          let call = PartCall { ty: Some(ty.clone()), ..PartCall::new("part", variant) };
          self.call(target, call, position(variant, index, at))
        });
        let arguments = parts.collect::<Option<_>>()?;
        value = call_of(value, arguments, at);
      }
      let found =
        self.call(target, PartCall::new("variant", variant), vec![("name", text(label(variant), at))])?;
      let body = vec![returns(value, at)];
      let branch = Conditional { condition: Condition::Value(found), body, otherwise: Vec::new() };
      statements.push(statement(StatementKind::If(branch), at));
    }
    let problem =
      self.call(target, PartCall::whole("no_variant", span), vec![("names", list(names, span))])?;
    statements.push(statement(StatementKind::Fail(Transfer::Value(problem)), span));
    Some(statements)
  }

  fn body(&self, target: &Target<'_>) -> Option<Vec<Statement>> {
    match (self.method.is_static, target.definition.is_struct) {
      (true, true) => self.make_struct(target),
      (true, false) => self.make_enum(target),
      (false, false) if self.part("variant").is_some() => self.read_enum(target),
      // Without `field` nobody looks inside, so any type is good.
      (false, false) if self.part("field").is_some() => None,
      (false, _) => self.read_struct(target),
    }
  }

  /// The function that takes any field says what its type needs.
  fn bounds(&self, is_struct: bool) -> Option<&'a TypeParameter> {
    let inside = if is_struct { "field" } else { "part" };
    let function = self.part(inside).or_else(|| self.part("finish"))?;
    function.generics.first()
  }
}

/// Which function of the recipe, where, and its type argument if it needs one.
struct PartCall<'m> {
  part: &'static str,
  member: Option<&'m Member>,
  span: Span,
  ty: Option<TypeNode>,
}

impl<'m> PartCall<'m> {
  fn new(part: &'static str, member: &'m Member) -> Self {
    Self { part, member: Some(member), span: member.name.span, ty: None }
  }

  /// A function that sees the whole type.
  fn whole(part: &'static str, span: Span) -> Self {
    Self { part, member: None, span, ty: None }
  }
}

fn position(variant: &Member, index: usize, at: Span) -> Vec<(&'static str, Expr)> {
  let count = variant.payload.len();
  vec![("name", text(label(variant), at)), ("position", number(index, at)), ("count", number(count, at))]
}

/// Changes each name of a type, at any depth.
fn rename(node: &mut TypeNode, span: Span, change: &mut impl FnMut(&str) -> Option<Text>) {
  let name = |name: &mut Name| (name.span, name.after) = (span, span);
  name(&mut node.name);
  node.frozen.iter_mut().for_each(name);
  match &mut node.kind {
    TypeKind::Name { arguments } | TypeKind::Family { arguments } => {
      if let Some(text) = change(&node.name.text) {
        node.name.text = text;
      }
      arguments.iter_mut().for_each(|node| rename(node, span, change));
    }
    TypeKind::Shape { fields, .. } | TypeKind::Tuple { values: fields } => {
      fields.iter_mut().filter_map(|field| field.ty.as_mut()).for_each(|node| rename(node, span, change));
    }
    TypeKind::List { element, .. } => rename(element, span, change),
    TypeKind::Readonly(node) | TypeKind::Spread(node) => rename(node, span, change),
    TypeKind::Function { parameters, result, error } => {
      let inside = parameters.iter_mut().chain([&mut **result]).chain(error.as_deref_mut());
      inside.for_each(|node| rename(node, span, change));
    }
  }
}

fn imports_of(script: &Script) -> impl Iterator<Item = (&Import, &ImportedName)> {
  let imports = script.items.iter().filter_map(|item| match &item.kind {
    ItemKind::Import(import) if !item.exported => Some(import),
    _ => None,
  });
  imports.flat_map(|import| import.names.iter().map(move |name| (import, name)))
}

impl<'a> Derives<'a> {
  /// None if the import already has an error.
  fn recipe(&self, name: &'a Name) -> Result<Option<Recipe<'a>>, String> {
    let local = &*name.text;
    let own = self.script.items.iter().find(|item| {
      let value =
        matches!(item.kind, ItemKind::Function(_) | ItemKind::Statement(_) | ItemKind::Macro { .. });
      !value && declares(item, local)
    });
    let (item, interface, items, home) = if let Some(item) = own {
      (item, name.text.clone(), &self.script.items[..], None)
    } else if let Some((import, found)) =
      imports_of(self.script).find(|(_, found)| &*found.local.text == local)
    {
      let Module::File(module) = import.module else {
        return Err(format!("'{local}' is not an interface"));
      };
      let Export::Found(Found { item, module: Module::File(home), name }) =
        find_export(self.tree, module, &found.name.text)
      else {
        return Ok(None);
      };
      let items = self.tree.scripts.get(home as usize).map(|script| &script.items[..]).unwrap_or_default();
      (item, name, items, Some(home))
    } else {
      let hint = match local {
        "Encode" | "Decode" => format!(". Write: from \"std/data\" import {{ {local} }};"),
        "Check" => ". Write: from \"std/check\" import { Check };".to_owned(),
        "ToResponse" => ". Write: from \"peak/router\" import { ToResponse };".to_owned(),
        _ => String::new(),
      };
      return Err(format!("Unknown interface '{local}'{hint}"));
    };
    let ItemKind::Interface { methods, .. } = &item.kind else {
      return Err(format!("'{local}' is not an interface"));
    };
    let has_recipe = items.iter().any(|item| {
      let visible = item.exported || home.is_none();
      visible && matches!(&item.kind, ItemKind::Derive { interface: other } if other.text == interface)
    });
    match method_of(methods) {
      Some(method) if has_recipe => {
        let prefix = recipe_name(&interface, "");
        let functions = items.iter().filter_map(|item| match &item.kind {
          ItemKind::Function(function) if function.name.text.starts_with(&*prefix) => Some(&**function),
          _ => None,
        });
        let decorators = self.asked(home, functions).into_iter().collect();
        Ok(Some(Recipe { local, interface, items, home, method, decorators }))
      }
      _ => Err(format!("Nobody wrote a 'derive for {local}'. Write its impl")),
    }
  }

  /// The module that declares a type that a file names, and its name there.
  fn origin(&self, home: Option<u32>, name: &str) -> Option<(Module, Text)> {
    let script = home.map_or(Some(self.script), |home| self.tree.scripts.get(home as usize))?;
    let own = script.items.iter().any(|item| {
      matches!(item.kind, ItemKind::Type(_) | ItemKind::Alias { .. } | ItemKind::Interface { .. })
        && declares(item, name)
    });
    if own {
      return Some((Module::File(home?), name.into()));
    }
    let (import, found) = imports_of(script).find(|(_, found)| &*found.local.text == name)?;
    let Module::File(module) = import.module else { return None };
    match find_export(self.tree, module, &found.name.text) {
      Export::Found(found) => Some((found.module, found.name)),
      Export::Missing { .. } => None,
    }
  }

  /// A type as the file of the interface sees it, for this file.
  fn borrow(&mut self, node: &TypeNode, home: Option<u32>, span: Span) -> TypeNode {
    let mut node = node.clone();
    rename(&mut node, span, &mut |name| {
      let place = self.origin(Some(home?), name)?;
      let local = Text::from(format!("@{}.{name}", home?));
      self.imports.insert(local.clone(), place);
      Some(local)
    });
    node
  }

  /// The header of the impl and its method.
  fn derive(&mut self, recipe: &Recipe<'_>, target: &Target<'_>) -> Option<[Item; 2]> {
    let (definition, span) = (target.definition, target.span);
    let body = recipe.body(target)?;
    if let Some(home) = recipe.home {
      for part in ["field", "finish", "part", "variant", "no_variant"] {
        if recipe.part(part).is_some() {
          let place = (Module::File(home), recipe_name(&recipe.interface, part));
          self.imports.insert(recipe_name(recipe.local, part), place);
        }
      }
    }
    let needs = recipe.bounds(definition.is_struct);
    let mut generics = definition.generics.clone();
    for generic in &mut generics {
      for bound in needs.map(|needs| &needs.bounds[..]).unwrap_or_default() {
        let mut bound = self.borrow(bound, recipe.home, span);
        rename(&mut bound, span, &mut |name| {
          needs.filter(|needs| &*needs.name.text == name).map(|_| generic.name.text.clone())
        });
        generic.bounds.push(bound);
      }
    }
    let owner = Name { span, after: span, ..definition.name.clone() };
    let method = recipe.method;
    let mut signature =
      |node: &Option<TypeNode>| node.as_ref().map(|node| self.borrow(node, recipe.home, span));
    let parameters = method.parameters.iter().map(|parameter| Parameter {
      name: named(&parameter_name(&parameter.name.text), span),
      ty: signature(&parameter.ty),
      converts: false,
      is_note: false,
      fallback: None,
    });
    let parameters = parameters.collect();
    let (result, error) = (signature(&method.result), signature(&method.error));
    let function = FunctionNode {
      name: named(&method.name.text, span),
      owner: Some(owner.clone()),
      is_required: false,
      foreign: None,
      first: span,
      generics: Vec::new(),
      parameters,
      result,
      error,
      body,
      after: span,
      ..method.clone()
    };
    let arguments = definition.generics.iter().map(|source| {
      let name = source.name.clone();
      TypeNode { name, kind: TypeKind::Name { arguments: Vec::new() }, frozen: Vec::new() }
    });
    let kind = TypeKind::Name { arguments: arguments.collect() };
    let ty = TypeNode { name: owner.clone(), kind, frozen: Vec::new() };
    let interface = TypeNode {
      name: named(recipe.local, span),
      kind: TypeKind::Name { arguments: Vec::new() },
      frozen: Vec::new(),
    };
    let header =
      Impl { generics, target: owner, ty, interface: Some(interface), is_default: false, is_readonly: false };
    Some([
      Item { start: span, exported: false, kind: ItemKind::Impl(header) },
      Item { start: span, exported: false, kind: ItemKind::Function(Rc::new(function)) },
    ])
  }

  /// The names that only the code of the impls has.
  fn import_items(self) -> impl Iterator<Item = Item> {
    self.imports.into_iter().map(|(local, (module, name))| {
      let name = ImportedName { name: named(&name, Span::default()), local: named(&local, Span::default()) };
      let path = named("", Span::default());
      let import = Import { path, names: vec![name], space: None, only_impls: false, module };
      Item { start: Span::default(), exported: false, kind: ItemKind::Import(import) }
    })
  }
}

/// The code of the derives of one type, and the constants that it uses.
fn write_type<'a>(
  derives: &mut Derives<'a>,
  definition: &'a TypeItem,
  problems: &mut Vec<Diagnostic>,
) -> Vec<Item> {
  let notes = derives.notes(definition);
  let (mut items, mut complete) = (Vec::new(), true);
  for name in &definition.derives {
    let target = Target { definition, span: name.span, notes: &notes };
    let result = derives.recipe(name).and_then(|recipe| {
      let Some(recipe) = recipe else {
        complete = false;
        return Ok(());
      };
      let Some(written) = derives.derive(&recipe, &target) else {
        let kind = if definition.is_struct { "a struct" } else { "an enum" };
        return Err(format!("The 'derive for {}' is not for {kind}", name.text));
      };
      items.extend(written);
      Ok(())
    });
    if let Err(message) = result {
      complete = false;
      problems.push(*error(name.span, "C332", message));
    }
  }
  if complete {
    notes.reject_unread();
  }
  let mut written = derives.constants(definition, &notes);
  written.append(&mut items);
  problems.append(&mut notes.problems.borrow_mut());
  written
}

/// Puts the impls of each `@derive` before its type. The tree has the files that
/// this one imports.
pub(crate) fn write_derives(tree: &Tree, script: &mut Script) -> Vec<Diagnostic> {
  let mut derives = Derives { tree, script, imports: HashMap::new() };
  let mut problems = Vec::new();
  derives.check_declarations(&mut problems);
  let mut written: Vec<(usize, Vec<Item>)> = Vec::new();
  for (at, item) in derives.script.items.iter().enumerate() {
    if let ItemKind::Type(definition) = &item.kind {
      written.push((at, write_type(&mut derives, definition, &mut problems)));
    }
  }
  written.retain(|(_, items)| !items.is_empty());
  let mut imports: Vec<Item> = derives.import_items().collect();
  if written.is_empty() {
    return problems;
  }
  let mut written = written.into_iter().peekable();
  let mut items = Vec::with_capacity(script.items.len() + 2 * written.len() + imports.len());
  for (at, item) in std::mem::take(&mut script.items).into_iter().enumerate() {
    while let Some((_, found)) = written.next_if(|(place, _)| *place == at) {
      items.extend(found);
    }
    items.push(item);
  }
  items.append(&mut imports);
  script.items = items;
  problems
}
