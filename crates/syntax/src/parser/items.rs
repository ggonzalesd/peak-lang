//! What a file declares at the top level.

use std::collections::HashSet;
use std::rc::Rc;

use peak_source::{Diagnostic, Result, Span};

use super::Parser;
use super::functions::Declaration;
use super::functions::reject_pack;
use super::imports::{find_names, used_names};
use super::macros::reject_shared_names;
use super::recipes::check_recipes;
use crate::ast::{
  FunctionNode, Impl, Item, ItemKind, Member, Name, Note, Script, StatementKind, Text, TypeItem, TypeKind,
  TypeNode,
};
use crate::error;
use crate::lexer::TokenKind;

#[derive(Clone, Copy, PartialEq)]
enum Access {
  Default,
  Public,
  Private,
}

/// The names of imported structs start a literal like the ones of the file.
/// Leaves out the statements and items that have the errors.
pub(crate) fn parse(
  source: &str,
  file: u32,
  mut structs: HashSet<Text>,
  open_end: bool,
) -> (Script, Vec<Diagnostic>) {
  let mut spaces = HashSet::new();
  find_names(source, file, &mut structs, &mut spaces);
  let mut parser = Parser::new(source, file, structs, spaces);
  parser.open_end = open_end;
  let mut items = Vec::new();
  if let Err(problem) = parser.advance() {
    parser.recover_item(parser.mark(), problem);
  }
  while !parser.at(TokenKind::Eof) {
    let start = parser.mark();
    if let Err(problem) = parser.item(&mut items) {
      parser.recover_item(start, problem);
    }
  }
  for item in &mut items {
    if let ItemKind::Import(import) = &mut item.kind
      && let Some(space) = &import.space
    {
      import.names = used_names(&space.text, &parser.used);
    }
  }
  reject_shared_names(&items, &mut parser.errors);
  check_recipes(&items, &mut parser.errors);
  (Script { items, ..Script::default() }, parser.errors)
}

fn label(member: &Member) -> &str {
  member.label.as_deref().unwrap_or(&member.name.text)
}

impl Parser<'_> {
  /// Appends the next item and what it brings.
  fn item(&mut self, items: &mut Vec<Item>) -> Result<()> {
    let (derives, notes) = self.attributes()?;
    let start = self.current.span;
    let exported = self.export_modifier()?;
    if !self.at_type() {
      self.reject_attributes(&derives, &notes)?;
    }
    let kind = if (exported && self.at(TokenKind::OpenBrace))
      || ((self.word("from") || self.word("import")) && self.peek_kind() == TokenKind::Text)
    {
      ItemKind::Import(self.import_names(exported)?)
    } else if self.at_type() {
      ItemKind::Type(TypeItem { derives, notes, ..self.type_definition()? })
    } else if self.word("type") && self.peek_kind() == TokenKind::Identifier {
      self.alias()?
    } else if self.word("interface") && self.peek_kind() == TokenKind::Identifier {
      self.interface_definition(false)?
    } else if self.at_readonly("interface") {
      self.advance()?;
      self.interface_definition(true)?
    } else if self.word("parallel") && self.peek().is_word("record") {
      return Err(self.fail("C370", "Every thread can have a record, so it does not need 'parallel'"));
    } else if self.word("parallel") && self.peek().is_word("enum") {
      return Err(self.fail("C370", "Only a struct or a function can be 'parallel'"));
    } else if self.word("fn") || self.at_async_function() {
      let declaration = self.function_keyword(Declaration::default())?;
      ItemKind::Function(Rc::new(self.function(declaration)?))
    } else if self.word("native") && self.peek_kind() == TokenKind::Identifier {
      self.advance()?;
      self.reject_parallel("A native function cannot be 'parallel'")?;
      let declaration = self.function_keyword(Declaration { is_native: true, ..Declaration::default() })?;
      ItemKind::Function(Rc::new(self.function(declaration)?))
    } else if self.at_extern() {
      return self.external(items, exported);
    } else if self.at_macro() {
      return self.macro_definition(items, start, exported);
    } else if self.at_recipe() {
      return self.recipe(items, start, exported);
    } else if self.at_decorator() {
      return self.decorator(items, start, exported);
    } else if self.at_default_impl() {
      self.advance()?;
      self.advance()?;
      return self.implementation(items, start, exported, (true, false));
    } else if self.at_readonly("impl") {
      self.advance()?;
      self.advance()?;
      return self.implementation(items, start, exported, (false, true));
    } else if self.word("impl") {
      self.advance()?;
      return self.implementation(items, start, exported, (false, false));
    } else {
      let test = !exported && self.at_test();
      let mut statement = if test { self.test_statement()? } else { self.statement()? };
      if let StatementKind::Let(binding) = &mut statement.kind {
        binding.exported = exported;
      }
      ItemKind::Statement(statement)
    };
    items.push(Item { start, exported, kind });
    Ok(())
  }

  /// What goes before a type: `@derive(Encode, Decode)` and its decorators.
  fn attributes(&mut self) -> Result<(Vec<Name>, Vec<Note>)> {
    let (mut derives, mut notes) = (Vec::new(), Vec::new());
    while self.take(TokenKind::At)? {
      if self.word("name") {
        return Err(self.fail("C332", "@name goes before a field or a variant"));
      }
      if !self.word("derive") {
        notes.push(self.note()?);
      } else if derives.is_empty() {
        derives = self.derive_attribute()?;
      } else {
        return Err(self.fail("C332", "Only one @derive goes before a type. It can take several interfaces"));
      }
    }
    if !self.at_type() && !self.word("export") {
      self.reject_attributes(&derives, &notes)?;
    }
    Ok((derives, notes))
  }

  fn reject_attributes(&self, derives: &[Name], notes: &[Note]) -> Result<()> {
    if !derives.is_empty() {
      return Err(self.fail("C332", "@derive goes before a struct, a record or an enum"));
    }
    match notes.first() {
      Some(note) => {
        let message = format!("'@{}' goes before a type, a field or a variant", note.name.text);
        Err(error(note.name.span, "C332", message))
      }
      None => Ok(()),
    }
  }

  fn derive_attribute(&mut self) -> Result<Vec<Name>> {
    let mut derives: Vec<Name> = Vec::new();
    self.advance()?;
    self.expect(TokenKind::OpenParen)?;
    loop {
      let interface = self.annotation()?;
      let plain = matches!(&interface.kind, TypeKind::Name { arguments } if arguments.is_empty());
      if !plain || !interface.frozen.is_empty() {
        return Err(error(interface.name.span, "C332", "@derive takes the names of interfaces"));
      }
      if derives.iter().any(|other| other.text == interface.name.text) {
        return Err(error(interface.name.span, "C332", "Repeated interface in @derive"));
      }
      derives.push(interface.name);
      if !self.take(TokenKind::Comma)? {
        break;
      }
    }
    self.expect(TokenKind::CloseParen)?;
    Ok(derives)
  }

  pub(super) fn at_async_function(&mut self) -> bool {
    if self.word("parallel") {
      return ["fn", "async", "gen"].iter().any(|word| self.peek().is_word(word));
    }
    if self.word("async") {
      return self.peek().is_word("fn") || self.peek().is_word("gen");
    }
    self.word("gen") && self.peek().is_word("fn")
  }

  /// Takes `fn` and the words before it, and adds them to the declaration.
  fn function_keyword(&mut self, mut declaration: Declaration) -> Result<Declaration> {
    declaration.is_parallel = self.word("parallel");
    if declaration.is_parallel {
      self.advance()?;
      if !self.word("async") {
        return Err(self.fail("C344", "'parallel' goes before 'async fn'"));
      }
    }
    declaration.is_async = self.word("async");
    if declaration.is_async {
      self.advance()?;
    }
    declaration.is_generator = self.word("gen");
    if declaration.is_generator {
      if declaration.is_parallel {
        return Err(self.fail("C344", "A generator cannot be 'parallel'"));
      }
      self.advance()?;
    }
    self.keyword("fn")?;
    Ok(declaration)
  }

  fn reject_parallel(&mut self, message: &str) -> Result<()> {
    if self.word("parallel") { Err(self.fail("C344", message)) } else { Ok(()) }
  }

  fn export_modifier(&mut self) -> Result<bool> {
    if !self.word("export") {
      return Ok(false);
    }
    if !matches!(self.peek_kind(), TokenKind::Identifier | TokenKind::OpenBrace) {
      return Ok(false);
    }
    self.advance()?;
    let words = [
      "fn",
      "async",
      "gen",
      "parallel",
      "struct",
      "record",
      "enum",
      "type",
      "let",
      "const",
      "native",
      "interface",
      "impl",
      "default",
      "readonly",
      "macro",
      "derive",
      "decorator",
    ];
    if self.word("import") && self.peek_kind() == TokenKind::Text {
      return Ok(true);
    }
    if words.iter().any(|word| self.word(word)) || self.at(TokenKind::OpenBrace) {
      return Ok(true);
    }
    if self.at_extern() {
      return Ok(true);
    }
    let expected = "Expected fn, struct, record, enum, interface, type, let, const, impl, macro, derive, decorator or { after 'export'";
    Err(self.fail("C312", expected))
  }

  fn access_modifier(&mut self) -> Result<Access> {
    let private = self.word("private");
    if (!private && !self.word("public")) || self.peek_kind() == TokenKind::Colon {
      return Ok(Access::Default);
    }
    self.advance()?;
    Ok(if private { Access::Private } else { Access::Public })
  }

  /// `record` can also be the name of something else.
  fn at_type(&mut self) -> bool {
    self.word("struct")
      || (self.word("parallel") && self.peek().is_word("struct"))
      || self.word("enum")
      || (self.word("record") && self.peek_kind() == TokenKind::Identifier)
  }

  fn type_definition(&mut self) -> Result<TypeItem> {
    let is_parallel = self.word("parallel");
    if is_parallel {
      self.advance()?;
    }
    let is_record = self.word("record");
    let is_struct = is_record || self.word("struct");
    self.advance()?;
    let name = self.identifier()?;
    let generics = self.type_parameters()?;
    self.expect(TokenKind::OpenBrace)?;
    let mut members = Vec::new();
    if !is_struct && self.at(TokenKind::CloseBrace) {
      return Err(self.fail("C101", "An enum needs at least one variant"));
    }
    while !(is_struct && self.at(TokenKind::CloseBrace)) {
      let mut member = self.member_definition(is_struct, &members)?;
      if is_record && member.readonly {
        return Err(error(member.name.span, "C340", "The fields of a record are always readonly"));
      }
      if is_parallel && member.readonly {
        let message = "The fields of a parallel struct are always readonly";
        return Err(error(member.name.span, "C370", message));
      }
      member.readonly |= is_record || is_parallel;
      members.push(member);
      if !self.take(TokenKind::Comma)? || self.at(TokenKind::CloseBrace) {
        break;
      }
    }
    self.expect(TokenKind::CloseBrace)?;
    Ok(TypeItem {
      name,
      generics,
      is_struct,
      is_record,
      is_extern: false,
      is_parallel,
      members,
      derives: Vec::new(),
      notes: Vec::new(),
    })
  }

  /// A field or a variant, after the ones in `previous`.
  fn member_definition(&mut self, is_struct: bool, previous: &[Member]) -> Result<Member> {
    let (renamed, notes) = self.member_attributes(previous)?;
    let mut access = if is_struct { self.access_modifier()? } else { Access::Default };
    let mut readonly = false;
    if is_struct && self.word("readonly") && self.peek_kind() != TokenKind::Colon {
      readonly = true;
      self.advance()?;
      if access == Access::Default {
        access = self.access_modifier()?;
      }
    }
    let name = self.identifier()?;
    let mut ty = None;
    let mut written = Text::default();
    let mut payload = Vec::new();
    if is_struct {
      self.expect(TokenKind::Colon)?;
      let start = self.current.span;
      ty = Some(self.annotation()?);
      let length = self.last_end.saturating_sub(start.offset);
      let text = self.lexer.text_at(Span { length, ..start }).unwrap_or_default();
      written = text.split_whitespace().collect::<Vec<_>>().join(" ").into();
    } else if self.take(TokenKind::OpenParen)? {
      loop {
        payload.push(self.annotation()?);
        if !self.take(TokenKind::Comma)? {
          break;
        }
      }
      self.expect(TokenKind::CloseParen)?;
    }
    if renamed.is_none() && previous.iter().any(|member| member.label.as_ref() == Some(&name.text)) {
      return Err(error(name.span, "C332", format!("Another field has the name '{}'", name.text)));
    }
    let is_private = access == Access::Private;
    Ok(Member { name, ty, payload, is_private, readonly, label: renamed, written, notes })
  }

  /// The name of `@name` and the decorators.
  fn member_attributes(&mut self, previous: &[Member]) -> Result<(Option<Text>, Vec<Note>)> {
    let (mut renamed, mut notes) = (None, Vec::new());
    while self.take(TokenKind::At)? {
      if self.word("derive") {
        return Err(self.fail("C332", "@derive goes before a struct, a record or an enum"));
      }
      if !self.word("name") {
        notes.push(self.note()?);
        continue;
      }
      if renamed.is_some() {
        return Err(self.fail("C332", "Repeated @name"));
      }
      self.advance()?;
      self.expect(TokenKind::OpenParen)?;
      let start = self.current.span;
      let written = self.plain_text("the name as plain text")?;
      if previous.iter().any(|member| label(member) == &*written) {
        return Err(error(start, "C332", format!("Another field has the name '{written}'")));
      }
      renamed = Some(written);
      self.expect(TokenKind::CloseParen)?;
    }
    Ok((renamed, notes))
  }

  fn alias(&mut self) -> Result<ItemKind> {
    self.advance()?;
    let name = self.identifier()?;
    let generics = self.type_parameters()?;
    self.expect(TokenKind::Assign)?;
    let target = self.annotation()?;
    self.end_statement()?;
    Ok(ItemKind::Alias { name, generics, target })
  }

  fn interface_definition(&mut self, is_readonly: bool) -> Result<ItemKind> {
    self.advance()?;
    let name = self.identifier()?;
    let generics = self.type_parameters()?;
    reject_pack(&generics, "An interface")?;
    self.expect(TokenKind::OpenBrace)?;
    let mut methods = Vec::new();
    while !self.take(TokenKind::CloseBrace)? {
      let start = self.mark();
      match self.interface_method(&name) {
        Ok(method) => methods.push(Rc::new(method)),
        Err(problem) => self.recover(start, problem)?,
      }
    }
    Ok(ItemKind::Interface { name, generics, methods, is_readonly })
  }

  fn interface_method(&mut self, interface: &Name) -> Result<FunctionNode> {
    let is_static = self.word("static");
    if is_static {
      self.advance()?;
    }
    self.reject_parallel("An interface only asks for 'async'. 'parallel' goes in the impl")?;
    let owner = Some(interface.clone());
    let declaration = self.function_keyword(Declaration {
      owner,
      is_static,
      in_interface: true,
      ..Declaration::default()
    })?;
    self.function(declaration)
  }

  /// An impl and its methods, which are items too.
  /// `default` can also be the name of something else.
  fn at_default_impl(&mut self) -> bool {
    self.word("default") && self.peek().is_word("impl")
  }

  /// `readonly impl` or `readonly interface`.
  fn at_readonly(&mut self, word: &str) -> bool {
    self.word("readonly") && self.peek().is_word(word)
  }

  fn implementation(
    &mut self,
    items: &mut Vec<Item>,
    start: Span,
    exported: bool,
    (is_default, is_readonly): (bool, bool),
  ) -> Result<()> {
    let header = Impl { is_default, is_readonly, ..self.impl_header()? };
    if is_default && header.interface.is_none() {
      let message = "A 'default impl' is for an interface, as in default impl Display for User";
      return Err(error(start, "C368", message));
    }
    let target = header.target.clone();
    let interface = header.interface.is_some();
    items.push(Item { start, exported, kind: ItemKind::Impl(header) });
    self.expect(TokenKind::OpenBrace)?;
    while !self.take(TokenKind::CloseBrace)? {
      let start = self.mark();
      match self.impl_method(&target, interface) {
        Ok(method) => items.push(method),
        Err(problem) => self.recover(start, problem)?,
      }
    }
    Ok(())
  }

  fn impl_method(&mut self, target: &Name, interface: bool) -> Result<Item> {
    let start = self.current.span;
    if interface && self.word("private") {
      return Err(self.fail("C322", "The methods of an interface are public"));
    }
    let access = self.access_modifier()?;
    let is_static = self.word("static");
    if is_static {
      self.advance()?;
    }
    let is_private = access == Access::Private;
    let owner = Some(target.clone());
    let declaration =
      self.function_keyword(Declaration { owner, is_static, is_private, ..Declaration::default() })?;
    let method = Rc::new(self.function(declaration)?);
    Ok(Item { start, exported: false, kind: ItemKind::Function(method) })
  }

  /// Reads `impl<T> Type` or `impl<T> Interface for Type`.
  fn impl_header(&mut self) -> Result<Impl> {
    let generics = self.type_parameters()?;
    let inherent = "Expected a struct, an enum, a list or a basic type after 'impl'";
    let mut ty = self.impl_type(inherent)?;
    let mut interface = None;
    if self.word("for") {
      if !matches!(ty.kind, TypeKind::Name { .. }) || !ty.frozen.is_empty() {
        return Err(self.missing("C325", "Expected an interface before 'for'"));
      }
      self.advance()?;
      let target = self.impl_type("Expected a struct, an enum, a list or a basic type after 'for'")?;
      interface = Some(std::mem::replace(&mut ty, target));
    }
    let target = Name { text: type_text(&ty).into(), ..ty.name.clone() };
    Ok(Impl { generics, target, ty, interface, is_default: false, is_readonly: false })
  }

  fn impl_type(&mut self, message: &'static str) -> Result<TypeNode> {
    if !self.at(TokenKind::Identifier) && !self.at(TokenKind::OpenParen) {
      return Err(self.fail("C258", message));
    }
    self.annotation()
  }
}

/// How messages call the target of an impl: `Box`, `T[]` or `readonly T[]`.
fn type_text(node: &TypeNode) -> String {
  match &node.kind {
    TypeKind::List { element, .. } => format!("{}[]", type_text(element)),
    TypeKind::Readonly(list) => format!("readonly {}", type_text(list)),
    _ => node.name.text.to_string(),
  }
}
