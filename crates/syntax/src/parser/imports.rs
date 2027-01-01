//! Imports, and what has to be known about a file before parsing it.

use std::collections::HashSet;

use peak_source::{Result, Span};

use super::Parser;
use crate::ast::{Import, ImportedName, Module, Name, Text};
use crate::derive::{Derive, derive_imports};
use crate::lexer::{Lexer, Token, TokenKind};

/// Reads tokens and leaves their errors for the parser.
struct Scanner<'a> {
  lexer: Lexer<'a>,
  current: Token<'a>,
}

impl<'a> Scanner<'a> {
  fn new(source: &'a str, file: u32) -> Self {
    let lexer = Lexer::new(source, file);
    let current = Token { kind: TokenKind::Eof, span: Span::default(), text: "", error: None };
    Self { lexer, current }
  }

  /// Skips the wrong tokens. False at the end.
  fn scan(&mut self) -> bool {
    self.current = self.lexer.next_or_skip();
    while self.current.error.is_some() {
      self.current = self.lexer.next_or_skip();
    }
    self.usable()
  }

  fn usable(&self) -> bool {
    self.current.kind != TokenKind::Eof
  }

  fn name(&self) -> Name {
    Name { text: Text::from(self.current.text), span: self.current.span, after: Span::default() }
  }

  /// The names after `from "path"`. True if the scan can continue.
  fn names(&mut self, names: &mut Vec<ImportedName>) -> bool {
    let mut more = self.scan()
      && self.current.is_word("import")
      && self.scan()
      && self.current.kind == TokenKind::OpenBrace
      && self.scan();
    while more && self.current.kind == TokenKind::Identifier {
      let name = self.name();
      let mut local = name.clone();
      more = self.scan();
      if more && self.current.is_word("as") {
        more = self.scan();
        if more {
          local = self.name();
          more = self.scan();
        }
      }
      names.push(ImportedName { name, local });
      if more && self.current.kind == TokenKind::Comma {
        more = self.scan();
      }
    }
    self.usable()
  }
}

/// Finds the imports of a file before parsing it. Skips any syntax error.
pub(crate) fn scan_imports(source: &str, file: u32) -> Vec<Import> {
  let mut scanner = Scanner::new(source, file);
  let mut imports = Vec::new();
  let mut derived = Vec::new();
  let mut deriving = false;
  let mut more = scanner.scan();
  while more {
    let from = scanner.current.is_word("from");
    let whole = scanner.current.is_word("import");
    let attribute = scanner.current.kind == TokenKind::At;
    more = scanner.scan();
    if attribute && scanner.current.is_word("derive") {
      deriving = true;
    } else if deriving {
      derived.extend(Derive::named(scanner.current.text));
      deriving = scanner.current.kind != TokenKind::CloseParen;
    }
    if !(from || whole) || !more || scanner.current.kind != TokenKind::Text {
      continue;
    }
    let path = scanner.name();
    let mut names = Vec::new();
    let mut space = None;
    if from {
      more = scanner.names(&mut names);
    } else {
      more = scanner.scan();
      if more && scanner.current.is_word("as") && scanner.scan() {
        space = Some(scanner.name());
      }
    }
    let only_impls = whole && space.is_none();
    imports.push(Import { path, names, space, only_impls, module: Module::Builtin });
  }
  imports.extend(derive_imports(&derived));
  imports
}

/// The names of a module that the file uses, each one once.
pub(super) fn used_names(space: &str, used: &[Name]) -> Vec<ImportedName> {
  let mut names: Vec<ImportedName> = Vec::new();
  for local in used {
    let Some((first, name)) = local.text.split_once('.') else { continue };
    if first == space && names.iter().all(|known| known.local.text != local.text) {
      names.push(ImportedName { name: Name { text: name.into(), ..local.clone() }, local: local.clone() });
    }
  }
  names
}

/// The names of structs, aliases and imported modules must be known before
/// parsing their first use.
pub(super) fn find_names(source: &str, file: u32, structs: &mut HashSet<Text>, spaces: &mut HashSet<Text>) {
  let mut scanner = Scanner::new(source, file);
  let mut after_struct = false;
  // How many words of `import "path" as` come before the token.
  let mut importing = 0;
  while scanner.scan() {
    let name = scanner.current.kind == TokenKind::Identifier;
    if after_struct && name {
      structs.insert(Text::from(scanner.current.text));
    }
    importing = match importing {
      1 if scanner.current.kind == TokenKind::Text => 2,
      2 if scanner.current.is_word("as") => 3,
      3 if name => {
        spaces.insert(Text::from(scanner.current.text));
        0
      }
      _ => usize::from(scanner.current.is_word("import")),
    };
    after_struct = ["struct", "record", "type"].iter().any(|word| scanner.current.is_word(word));
  }
}

impl Parser<'_> {
  fn imported_names(&mut self) -> Result<Vec<ImportedName>> {
    self.expect(TokenKind::OpenBrace)?;
    let mut names = Vec::new();
    loop {
      let name = self.identifier()?;
      let mut local = name.clone();
      if self.word("as") {
        self.advance()?;
        local = self.identifier()?;
      }
      names.push(ImportedName { name, local });
      if !self.take(TokenKind::Comma)? || self.at(TokenKind::CloseBrace) {
        break;
      }
    }
    self.expect(TokenKind::CloseBrace)?;
    Ok(names)
  }

  fn module_path(&mut self, word: &str) -> Result<Name> {
    self.keyword(word)?;
    if !self.at(TokenKind::Text) {
      return Err(self.fail("C103", "Invalid module path"));
    }
    self.take_name()
  }

  /// `from "path" import { a };`, `export { a } from "path";`,
  /// `import "path";` or `import "path" as name;`.
  pub(super) fn import_names(&mut self, exported: bool) -> Result<Import> {
    let mut space = None;
    let whole = self.word("import");
    let (path, names) = if whole {
      let path = self.module_path("import")?;
      if !exported && self.word("as") {
        self.advance()?;
        space = Some(self.identifier()?);
      }
      (path, Vec::new())
    } else if exported {
      let names = self.imported_names()?;
      (self.module_path("from")?, names)
    } else {
      let path = self.module_path("from")?;
      self.keyword("import")?;
      (path, self.imported_names()?)
    };
    self.end_statement()?;
    let only_impls = whole && space.is_none();
    Ok(Import { path, names, space, only_impls, module: Module::Builtin })
  }
}
