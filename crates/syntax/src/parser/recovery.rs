//! How the parser goes on after an error, to find the next ones.

use peak_source::{Diagnostic, Result, Span};

use super::Parser;
use crate::error;
use crate::lexer::TokenKind;

/// The words that start a statement, an item or a method.
const STARTS: &[&str] = &[
  "let",
  "const",
  "using",
  "if",
  "loop",
  "for",
  "return",
  "yield",
  "fail",
  "break",
  "continue",
  "fn",
  "async",
  "struct",
  "record",
  "enum",
  "interface",
  "impl",
  "macro",
  "export",
  "native",
  "extern",
  "private",
  "public",
  "static",
  "test",
  "describe",
  "from",
];

/// Where a statement, an item or a method starts.
#[derive(Clone, Copy)]
pub(super) struct Start {
  offset: u32,
  braces: u32,
  groups: u32,
  nesting: u32,
  block_depth: u32,
  shape_depth: u32,
  annotation_depth: u32,
}

impl Parser<'_> {
  pub(super) fn mark(&self) -> Start {
    Start {
      offset: self.current.span.offset,
      braces: self.braces,
      groups: self.groups,
      nesting: self.nesting,
      block_depth: self.block_depth,
      shape_depth: self.shape_depth,
      annotation_depth: self.annotation_depth,
    }
  }

  fn at_line_start(&self) -> bool {
    self.current.span.line > self.last_line
  }

  /// The start of an item in the first column. Inside a block it means that a
  /// brace is missing.
  pub(super) fn at_declaration(&mut self) -> bool {
    const ITEMS: [&str; 14] = [
      "fn",
      "struct",
      "record",
      "enum",
      "interface",
      "impl",
      "macro",
      "derive",
      "decorator",
      "default",
      "export",
      "native",
      "extern",
      "type",
    ];
    self.current.span.column == 1
      && (self.at_async_function()
        || (self.word("parallel") && self.peek().is_word("struct"))
        || (ITEMS.iter().any(|word| self.word(word))
          && matches!(self.peek_kind(), TokenKind::Identifier | TokenKind::OpenBrace | TokenKind::Text)))
  }

  fn skip(&mut self) {
    // Its error would only repeat the first one.
    let _ = self.advance();
  }

  /// Keeps the error and leaves the parser after the statement that has it.
  /// Gives the error back if the code around it cannot go on either.
  pub(super) fn recover(&mut self, start: Start, problem: Box<Diagnostic>) -> Result<()> {
    if self.embedded {
      return Err(problem);
    }
    self.nesting = start.nesting;
    self.block_depth = start.block_depth;
    self.shape_depth = start.shape_depth;
    self.annotation_depth = start.annotation_depth;
    loop {
      let inside = self.braces == start.braces;
      let moved = self.current.span.offset > start.offset && self.at_line_start();
      if inside && moved && STARTS.iter().any(|word| self.word(word)) {
        break;
      }
      if self.at(TokenKind::Eof) || (self.braces > 0 && self.at_declaration()) {
        return Err(problem);
      }
      if inside && self.at(TokenKind::Semicolon) {
        self.skip();
        // As in `[1, 2; 3];`, where the first one does not end the statement.
        let ends = self.groups <= start.groups || self.at_line_start() || self.at(TokenKind::CloseBrace);
        if ends {
          break;
        }
        continue;
      }
      let closes = self.at(TokenKind::CloseBrace);
      if inside && closes && start.braces > 0 {
        break;
      }
      self.skip();
      if closes && self.braces == start.braces {
        if self.at(TokenKind::Semicolon) {
          self.skip();
          break;
        }
        if self.at_line_start() && !self.word("else") {
          break;
        }
      }
    }
    self.groups = start.groups;
    self.errors.push(*problem);
    Ok(())
  }

  /// Like `recover`, for the items of a file. There is nothing around them.
  pub(super) fn recover_item(&mut self, start: Start, problem: Box<Diagnostic>) {
    if let Err(problem) = self.recover(start, problem) {
      self.errors.push(*problem);
      self.braces = 0;
      self.groups = 0;
    }
  }

  /// The semicolon of a statement. If only that is missing, the next line is
  /// read as if it was there.
  pub(super) fn end_statement(&mut self) -> Result<()> {
    if self.at(TokenKind::Semicolon) {
      return self.advance();
    }
    if self.open_end && self.at(TokenKind::Eof) {
      return Ok(());
    }
    // At the end of a line, the place is there and not in the next one.
    let problem = match self.last_span {
      Some(last) if self.at(TokenKind::Eof) || self.current.span.line > self.last_line => {
        let (offset, column) = (last.offset + last.length, last.column + last.length);
        error(Span { offset, column, length: 0, ..last }, "C100", "Expected ';'")
      }
      _ => self.missing("C100", "Expected ';'"),
    };
    let ends = match self.current.kind {
      TokenKind::CloseBrace | TokenKind::Eof => true,
      TokenKind::Identifier | TokenKind::Label => self.at_line_start(),
      _ => false,
    };
    if self.embedded || !ends {
      return Err(problem);
    }
    self.errors.push(*problem);
    Ok(())
  }
}
