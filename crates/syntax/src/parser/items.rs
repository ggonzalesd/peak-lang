//! What a file declares at the top level.

use std::collections::HashSet;
use std::rc::Rc;

use peak_source::{Diagnostic, Result, Span};

use super::Parser;
use super::functions::Declaration;
use super::imports::find_structs;
use crate::ast::{
  FunctionNode, Impl, Item, ItemKind, Member, Name, Script, StatementKind, Text, TypeItem, TypeKind, TypeNode,
};
use crate::derive::{Derive, derive, derive_import};
use crate::error;
use crate::lexer::{TokenKind, closes_types};

#[derive(Clone, Copy, PartialEq)]
enum Access {
  Default,
  Public,
  Private,
}

/// The names of imported structs start a literal like the ones of the file.
/// Leaves out the statements and items that have the errors.
pub(crate) fn parse(source: &str, file: u32, mut structs: HashSet<Text>) -> (Script, Vec<Diagnostic>) {
  find_structs(source, file, &mut structs);
  let mut parser = Parser::new(source, file, structs);
  let mut items = Vec::new();
  let mut derived = false;
  if let Err(problem) = parser.advance() {
    parser.recover_item(parser.mark(), problem);
  }
  while !parser.at(TokenKind::Eof) {
    let start = parser.mark();
    match parser.item(&mut items) {
      Ok(derives) => derived |= derives,
      Err(problem) => parser.recover_item(start, problem),
    }
  }
  if derived {
    let start = Span::default();
    items.push(Item { start, exported: false, kind: ItemKind::Import(derive_import()) });
  }
  (Script { items, library: None }, parser.errors)
}

fn label(member: &Member) -> &str {
  member.label.as_deref().unwrap_or(&member.name.text)
}

impl Parser<'_> {
  /// Appends the next item and what it brings. True if it derived interfaces.
  fn item(&mut self, items: &mut Vec<Item>) -> Result<bool> {
    let derives = self.derive_attribute()?;
    let start = self.current.span;
    let exported = self.export_modifier()?;
    if !derives.is_empty() && !self.at_type() {
      return Err(self.fail("C332", "@derive goes before a struct, a record or an enum"));
    }
    let kind = if (exported && self.at(TokenKind::OpenBrace))
      || (self.word("from") && self.peek_kind() == TokenKind::Text)
    {
      ItemKind::Import(self.import_names(exported)?)
    } else if self.at_type() {
      let definition = self.type_definition()?;
      for (interface, span) in &derives {
        items.extend(derive(&definition, *interface, *span));
      }
      ItemKind::Type(definition)
    } else if self.word("type") && self.peek_kind() == TokenKind::Identifier {
      self.alias()?
    } else if self.word("interface") && self.peek_kind() == TokenKind::Identifier {
      self.interface_definition()?
    } else if self.word("fn") || self.at_async_function() {
      let declaration = self.function_keyword(Declaration::default())?;
      ItemKind::Function(Rc::new(self.function(declaration)?))
    } else if self.word("native") && self.peek_kind() == TokenKind::Identifier {
      self.advance()?;
      self.reject_parallel("A native function cannot be 'parallel'")?;
      let declaration = self.function_keyword(Declaration { is_native: true, ..Declaration::default() })?;
      ItemKind::Function(Rc::new(self.function(declaration)?))
    } else if self.word("impl") {
      self.advance()?;
      self.implementation(items, start, exported)?;
      return Ok(false);
    } else {
      let test = !exported && self.at_test();
      let mut statement = if test { self.test_statement()? } else { self.statement()? };
      if let StatementKind::Let(binding) = &mut statement.kind {
        binding.exported = exported;
      }
      ItemKind::Statement(statement)
    };
    items.push(Item { start, exported, kind });
    Ok(!derives.is_empty())
  }

  /// Reads `@derive(Encode, Decode)`, if it is there.
  fn derive_attribute(&mut self) -> Result<Vec<(Derive, Span)>> {
    let mut derives: Vec<(Derive, Span)> = Vec::new();
    if !self.take(TokenKind::At)? {
      return Ok(derives);
    }
    self.attribute_name("derive")?;
    self.expect(TokenKind::OpenParen)?;
    loop {
      let interface = if self.word("Encode") {
        Derive::Encode
      } else if self.word("Decode") {
        Derive::Decode
      } else {
        return Err(self.fail("C332", "@derive can write Encode and Decode"));
      };
      if derives.len() == 2 || derives.first().is_some_and(|(first, _)| *first == interface) {
        return Err(self.fail("C332", "Repeated interface in @derive"));
      }
      derives.push((interface, self.current.span));
      self.advance()?;
      if !self.take(TokenKind::Comma)? {
        break;
      }
    }
    self.expect(TokenKind::CloseParen)?;
    if !self.at_type() && !self.word("export") {
      return Err(self.fail("C332", "@derive goes before a struct, a record or an enum"));
    }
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

  fn attribute_name(&mut self, name: &str) -> Result<()> {
    if !self.word(name) {
      return Err(self.fail("C332", format!("Unknown attribute. Here only @{name} is possible")));
    }
    self.advance()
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
    ];
    if words.iter().any(|word| self.word(word)) || self.at(TokenKind::OpenBrace) {
      return Ok(true);
    }
    if self.word("impl") {
      return Err(self.fail("C312", "Export the type. Its methods go with it"));
    }
    Err(
      self.fail("C312", "Expected fn, struct, record, enum, interface, type, let, const or { after 'export'"),
    )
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
      || self.word("enum")
      || (self.word("record") && self.peek_kind() == TokenKind::Identifier)
  }

  /// A struct, a record or an enum.
  fn type_definition(&mut self) -> Result<TypeItem> {
    let is_record = self.word("record");
    let is_struct = is_record || self.word("struct");
    self.advance()?;
    let name = self.identifier()?;
    let generics = self.type_parameters()?;
    self.expect(TokenKind::OpenBrace)?;
    let mut members = Vec::new();
    loop {
      let mut member = self.member_definition(is_struct, &members)?;
      if is_record && member.readonly {
        return Err(error(member.name.span, "C340", "The fields of a record are always readonly"));
      }
      member.readonly |= is_record;
      members.push(member);
      if !self.take(TokenKind::Comma)? || self.at(TokenKind::CloseBrace) {
        break;
      }
    }
    self.expect(TokenKind::CloseBrace)?;
    Ok(TypeItem { name, generics, is_struct, is_record, members })
  }

  /// A field or a variant, after the ones in `previous`.
  fn member_definition(&mut self, is_struct: bool, previous: &[Member]) -> Result<Member> {
    let mut renamed = None;
    if self.take(TokenKind::At)? {
      self.attribute_name("name")?;
      self.expect(TokenKind::OpenParen)?;
      let start = self.current.span;
      let written = self.plain_text("the name as plain text")?;
      if previous.iter().any(|member| label(member) == &*written) {
        return Err(error(start, "C332", format!("Another field has the name '{written}'")));
      }
      renamed = Some(written);
      self.expect(TokenKind::CloseParen)?;
    }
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
    let mut payload = Vec::new();
    if is_struct {
      self.expect(TokenKind::Colon)?;
      ty = Some(self.annotation()?);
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
    Ok(Member { name, ty, payload, is_private, readonly, label: renamed })
  }

  fn alias(&mut self) -> Result<ItemKind> {
    self.advance()?;
    let name = self.take_name()?;
    let generics = self.type_parameters()?;
    self.expect(TokenKind::Assign)?;
    let target = self.annotation()?;
    self.end_statement()?;
    Ok(ItemKind::Alias { name, generics, target })
  }

  fn interface_definition(&mut self) -> Result<ItemKind> {
    self.advance()?;
    let name = self.take_name()?;
    let generics = self.type_parameters()?;
    self.expect(TokenKind::OpenBrace)?;
    let mut methods = Vec::new();
    while !self.take(TokenKind::CloseBrace)? {
      let start = self.mark();
      match self.interface_method(&name) {
        Ok(method) => methods.push(Rc::new(method)),
        Err(problem) => self.recover(start, problem)?,
      }
    }
    Ok(ItemKind::Interface { name, generics, methods })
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
  fn implementation(&mut self, items: &mut Vec<Item>, start: Span, exported: bool) -> Result<()> {
    let header = self.impl_header()?;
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

  /// Reads `impl Type` or `impl Interface for Type`.
  fn impl_header(&mut self) -> Result<Impl> {
    if !self.at(TokenKind::Identifier) {
      return Err(self.fail("C258", "Expected a struct or an enum after 'impl'"));
    }
    let mut name = self.take_name()?;
    // The lexer is after the < because nothing has looked ahead yet.
    let next = if self.at(TokenKind::Less) { closes_types(self.lexer) } else { Some(self.current) };
    let mut interface = None;
    if next.is_some_and(|next| next.is_word("for")) {
      let mut implemented = name;
      let arguments =
        if self.at(TokenKind::Less) { self.type_arguments(&mut implemented)? } else { Vec::new() };
      let kind = TypeKind::Name { arguments };
      interface = Some(TypeNode { name: implemented, kind, frozen: Vec::new() });
      self.advance()?;
      let readonly = self.word("readonly") && self.peek_kind() != TokenKind::OpenBrace;
      if readonly {
        self.advance()?;
      }
      let limited = self.at(TokenKind::OpenParen);
      if !self.at(TokenKind::Identifier) && !limited {
        let message = "Expected a struct, an enum, a list or a basic type after 'for'";
        return Err(self.fail("C258", message));
      }
      // T[] or (T: Interface)[].
      if limited || readonly || self.peek_kind() == TokenKind::OpenBracket {
        return self.list_impl(limited, readonly, interface);
      }
      name = self.take_name()?;
    }
    let generics = self.type_parameters()?;
    Ok(Impl { target: name, is_list: false, is_readonly: false, generics, interface })
  }

  fn list_impl(&mut self, limited: bool, readonly: bool, interface: Option<TypeNode>) -> Result<Impl> {
    let span = self.current.span;
    if limited {
      self.advance()?;
    }
    let parameter = self.type_parameter()?;
    if limited {
      self.expect(TokenKind::CloseParen)?;
    }
    let after = self.current.span;
    self.expect(TokenKind::OpenBracket)?;
    if !self.at(TokenKind::CloseBracket) {
      return Err(self.fail("C258", "Arrays cannot implement interfaces, only lists such as T[]"));
    }
    self.advance()?;
    let text = Text::from(format!("{}{}[]", if readonly { "readonly " } else { "" }, parameter.name.text));
    let target = Name { text, span, after };
    Ok(Impl { target, is_list: true, is_readonly: readonly, generics: vec![parameter], interface })
  }
}
