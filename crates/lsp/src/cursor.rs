//! The code around the cursor, which is almost never complete.

use peak_check::{CURSOR, Place};
use peak_syntax::lexer::{Lexer, Token, TokenKind};

use crate::documents::{Document, Documents};
use crate::index::Index;

/// A bracket without its pair before the cursor.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Open {
  pub kind: TokenKind,
  /// Where the name before the bracket ends.
  pub name: Option<usize>,
  /// The name follows a dot.
  pub is_member: bool,
  /// The commas between the bracket and the cursor.
  pub commas: usize,
  /// The name of the argument at the cursor, as in `f(size: 1`.
  pub argument: Option<(usize, usize)>,
}

#[derive(Debug)]
pub(crate) struct Cursor<'t> {
  pub text: &'t str,
  /// The word at the cursor. Empty between two tokens.
  pub start: usize,
  pub end: usize,
  /// The token before the word.
  pub previous: Option<(TokenKind, &'t str)>,
  /// From the outer one to the inner one.
  pub open: Vec<Open>,
  /// Of the text around the cursor. The code between its braces can have names.
  pub quote: Option<char>,
}

fn is_word(byte: u8) -> bool {
  byte == b'_' || byte.is_ascii_alphanumeric()
}

/// True if a comment is open at the end. The text has no code.
fn in_comment(mut text: &str) -> bool {
  while let Some(start) = text.find('/') {
    let comment = text.get(start..).unwrap_or_default();
    let (skipped, end) = if comment.starts_with("/*") { (2, "*/") } else { (0, "\n") };
    let Some(length) = comment.get(skipped..).and_then(|rest| rest.find(end)) else { return true };
    text = comment.get(skipped + length + end.len()..).unwrap_or_default();
  }
  false
}

impl<'t> Cursor<'t> {
  /// None in a comment or in a number.
  pub(crate) fn new(text: &'t str, offset: usize) -> Option<Self> {
    let bytes = text.as_bytes();
    let before = bytes.get(..offset)?;
    let start = offset - before.iter().rev().take_while(|byte| is_word(**byte)).count();
    let end = offset + bytes.get(offset..)?.iter().take_while(|byte| is_word(**byte)).count();
    if bytes.get(start).is_some_and(u8::is_ascii_digit) && start < end {
      return None;
    }
    let mut cursor = Self { text, start, end, previous: None, open: Vec::new(), quote: None };
    let mut lexer = Lexer::new(text, 0);
    let mut last: [Option<Token<'t>>; 2] = [None, None];
    let mut stop = 0;
    loop {
      let token = lexer.next_or_skip();
      let from = token.span.offset as usize;
      if token.kind == TokenKind::Eof || from >= start {
        break;
      }
      stop = (from + token.span.length as usize).max(from + 1);
      // Only the comments without an end are tokens.
      if token.kind == TokenKind::Comment {
        return None;
      }
      // One without its end goes on until the end of the line.
      let inside = stop > start || token.error.is_some() && stop == start;
      if inside && matches!(token.kind, TokenKind::Text | TokenKind::LongText) {
        cursor.quote = Some(if token.kind == TokenKind::Text { '"' } else { '`' });
        break;
      }
      cursor.read(&token, last);
      last = [last[1].take(), Some(token)];
    }
    if cursor.quote.is_none() && in_comment(text.get(stop.min(start)..start)?) {
      return None;
    }
    cursor.previous = last[1].as_ref().map(|token| (token.kind, token.text));
    Some(cursor)
  }

  fn read(&mut self, token: &Token<'t>, last: [Option<Token<'t>>; 2]) {
    match token.kind {
      TokenKind::OpenBrace | TokenKind::OpenParen | TokenKind::OpenBracket => {
        let [before, name] = last;
        let name = name.filter(|name| name.kind == TokenKind::Identifier);
        self.open.push(Open {
          kind: token.kind,
          name: name.map(|name| (name.span.offset + name.span.length) as usize),
          is_member: before.is_some_and(|before| before.kind == TokenKind::Dot),
          commas: 0,
          argument: None,
        });
      }
      TokenKind::CloseBrace | TokenKind::CloseParen | TokenKind::CloseBracket => {
        self.open.pop();
      }
      TokenKind::Comma => {
        if let Some(open) = self.open.last_mut() {
          open.commas += 1;
          open.argument = None;
        }
      }
      TokenKind::Colon => {
        if let (Some(open), [_, Some(name)]) = (self.open.last_mut(), last) {
          let start = name.span.offset as usize;
          open.argument = Some((start, start + name.span.length as usize));
        }
      }
      _ => {}
    }
  }

  /// A statement or an item can start here.
  pub(crate) fn starts_statement(&self) -> bool {
    self.quote.is_none()
      && self.previous.is_none_or(|(kind, _)| {
        matches!(kind, TokenKind::Semicolon | TokenKind::OpenBrace | TokenKind::CloseBrace)
      })
  }

  /// The word before the dot or the at sign that is before the cursor.
  pub(crate) fn owner(&self) -> &'t str {
    let before = self.text.get(..self.start).unwrap_or_default();
    let Some(before) = before.strip_suffix('.') else { return "" };
    let start = before.rfind(|c: char| c != '_' && !c.is_ascii_alphanumeric()).map_or(0, |at| at + 1);
    before
      .get(start..)
      .filter(|_| !before.get(..start).unwrap_or_default().ends_with('.'))
      .unwrap_or_default()
  }

  /// The word is the name of something new.
  pub(crate) fn declares(&self) -> bool {
    const WORDS: [&str; 10] =
      ["let", "const", "fn", "struct", "record", "enum", "interface", "type", "for", "as"];
    let line = self.text.get(..self.start).and_then(|before| before.rsplit('\n').next()).unwrap_or_default();
    let is_impl = line.trim_start().trim_start_matches("export ").starts_with("impl ");
    matches!(self.previous, Some((TokenKind::Identifier, word)) if WORDS.contains(&word) && !is_impl)
  }

  /// Checks the program with a name at the cursor. The statement can lack its
  /// end, so this tries the ones that would complete it. Gives the first that
  /// is good, or the last one.
  pub(crate) fn complete(
    &self,
    document: &Document,
    documents: &Documents,
    good: impl Fn(&Index) -> bool,
  ) -> Option<Index> {
    let before = self.text.get(..self.start)?;
    let after = self.text.get(self.end..)?;
    let (line, rest) = after.split_at(after.find('\n').unwrap_or(after.len()));
    let endings = self.endings();
    let mut last = None;
    for (near, far) in endings {
      let text = format!("{before}{CURSOR}{near}{line}{far}{rest}");
      let Some(index) = Index::new(&document.with_text(&text), documents) else { continue };
      if good(&index) {
        return Some(index);
      }
      last = Some(index);
    }
    last
  }

  /// What to write after the cursor and at the end of its line, from the most
  /// usual to the strangest.
  fn endings(&self) -> Vec<(String, &'static str)> {
    let mut endings: Vec<(String, &str)> = Vec::new();
    let mut add = |near: &str, far| endings.push((near.to_owned(), far));
    let inner = self.open.iter().rposition(|open| open.kind == TokenKind::OpenBrace).map_or(0, |at| at + 1);
    let first = self.open.iter().position(|open| open.kind != TokenKind::OpenBrace);
    let closed = [self.closers(inner), first.map(|at| self.closers(at)).unwrap_or_default()];
    add("", "");
    add("", ";");
    if let Some(quote) = self.quote {
      let before = self.text.get(..self.start).unwrap_or_default();
      let code = before.rfind('{').and_then(|at| before.get(at + 1..)).unwrap_or_default();
      let code = Cursor::new(code, code.len()).map(|code| code.closers(0)).unwrap_or_default();
      if !code.is_empty() {
        add(&code, "");
      }
      add(&format!("{code}}}"), "");
      for closed in closed {
        add(&format!("{code}}}{quote}{closed}"), ";");
        add(&format!("{code}}}{quote}{closed}"), ",");
      }
      return endings;
    }
    add("()", ";");
    if self.open.is_empty() || matches!(self.previous, Some((TokenKind::Colon | TokenKind::Arrow, _))) {
      add(" = 0;", "");
      add("", " {}");
      add("", " -> void {}");
    }
    if self.open.last().is_some_and(|open| open.kind == TokenKind::OpenBrace) {
      add("", ",");
      add(": 0", "");
      add(" => 0", "");
      add(": 0,", "");
      add(" => 0,", "");
      add(": 0 }", ";");
      add(" }", ";");
      add("", " }");
    }
    if self.previous.is_some_and(|(kind, _)| kind != TokenKind::Semicolon) {
      add("", " {}");
      add("", " }");
    }
    for closed in closed.iter().filter(|closed| !closed.is_empty()) {
      add(closed, ";");
      add(closed, ",");
      add(closed, " {}");
      add(closed, " -> void {}");
      add(&format!("(){closed}"), ";");
    }
    if self.has_angle() {
      let closed = &closed[0];
      add(&format!(">{closed}"), " = 0;");
      add(&format!(">{closed}"), " {}");
      add(&format!(">{closed}"), " -> void {}");
      add(&format!(">{closed}"), ",");
      add(">()", " -> void {}");
      add(">.a()", ";");
    }
    endings
  }

  /// The line can have a list of types without its end.
  fn has_angle(&self) -> bool {
    let line = self.text.get(..self.start).and_then(|before| before.rsplit('\n').next()).unwrap_or_default();
    line.replace("->", "").replace("=>", "").matches('>').count() < line.matches('<').count()
  }

  /// The brackets that end what is open since one of them.
  fn closers(&self, from: usize) -> String {
    let mut closed = String::new();
    for open in self.open.iter().skip(from).rev() {
      closed.push_str(match open.kind {
        TokenKind::OpenParen => ")",
        TokenKind::OpenBracket => "]",
        // Only a literal has a name before it. The others are blocks.
        _ if open.name.is_some() => "}",
        _ => ";}",
      });
    }
    closed
  }
}

pub(crate) fn has_offers(index: &Index) -> bool {
  index.offers().place != Place::Unknown
}

#[cfg(test)]
mod tests {
  use peak_syntax::lexer::TokenKind;

  use super::Cursor;

  fn at(text: &str) -> Option<Cursor<'_>> {
    Cursor::new(text, text.find('|').unwrap())
  }

  #[test]
  fn words() {
    let cursor = at("let a = us|").unwrap();
    assert_eq!((cursor.start, cursor.end), (8, 10));
    assert!(matches!(cursor.previous, Some((TokenKind::Assign, _))));
    assert!(at("let us|").unwrap().declares());
    assert!(at("let a = 1; us|").unwrap().starts_statement());
    assert!(at("// us|").is_none() && at("f(); // a.|").is_none() && at("let a = 12|").is_none());
    assert!(at("let a = \"{us|").unwrap().quote.is_some() && at("let a = \"{|").unwrap().quote.is_some());
    assert_eq!((at("  assert.|").unwrap().owner(), at("a.test.|").unwrap().owner()), ("assert", ""));
    assert!(at("let a = \"// us|\";").unwrap().quote.is_some());
  }

  #[test]
  fn brackets() {
    let cursor = at("fn f() { user.add([1, 2], size: |").unwrap();
    let call = cursor.open.last().unwrap();
    assert_eq!((call.commas, call.is_member, call.name), (1, true, Some(17)));
    assert_eq!(call.argument, Some((26, 30)));
    assert_eq!(cursor.closers(1), ")");
    assert_eq!(at("fn f() { a([b(|").unwrap().closers(1), ")])");
    assert_eq!(at("let a = User { |").unwrap().closers(0), "}");
    assert_eq!(at("a(x => { b(|").unwrap().closers(0), ");})");
    assert!(!at("impl Named for |").unwrap().declares());
  }
}
