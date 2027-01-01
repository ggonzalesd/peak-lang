//! The colors of a file.
//!
//! The lexer gives the ones of keywords, texts and numbers, also in code with
//! errors. The checker gives the ones of names, and a name that it does not
//! know gets the most likely one.

use std::collections::HashMap;

use peak_check::Meaning;
use peak_syntax::lexer::{Lexer, Token, TokenKind};

use crate::index::Index;
use crate::position::Lines;
use crate::words::{is_basic_type, is_keyword};

/// The names of the protocol, in the order of `Color`.
pub(crate) const TYPES: [&str; 17] = [
  "comment",
  "string",
  "number",
  "keyword",
  "operator",
  "type",
  "struct",
  "enum",
  "interface",
  "typeParameter",
  "enumMember",
  "function",
  "method",
  "property",
  "parameter",
  "variable",
  "macro",
];
pub(crate) const MODIFIERS: [&str; 3] = ["readonly", "defaultLibrary", "deprecated"];

const READONLY: u32 = 1;
const DEFAULT_LIBRARY: u32 = 2;
const DEPRECATED: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Color {
  Comment,
  Text,
  Number,
  Keyword,
  Operator,
  Type,
  Struct,
  Enum,
  Interface,
  TypeParameter,
  Variant,
  Function,
  Method,
  Property,
  Parameter,
  Variable,
  Macro,
}

fn color_of(meaning: Meaning) -> Color {
  match meaning {
    Meaning::Variable | Meaning::Constant => Color::Variable,
    Meaning::Parameter => Color::Parameter,
    Meaning::Function => Color::Function,
    Meaning::Macro | Meaning::Decorator => Color::Macro,
    Meaning::Method => Color::Method,
    Meaning::Field => Color::Property,
    Meaning::Variant => Color::Variant,
    Meaning::Struct => Color::Struct,
    Meaning::Enum => Color::Enum,
    Meaning::Alias => Color::Type,
    Meaning::Interface => Color::Interface,
    Meaning::TypeParameter => Color::TypeParameter,
    Meaning::Module => Color::Text,
  }
}

struct Painter<'t> {
  text: &'t str,
  /// By the offset of a name.
  known: HashMap<usize, (Color, u32)>,
  /// Start, end, color and modifiers.
  painted: Vec<(usize, usize, Color, u32)>,
}

/// Five numbers for each token, as the protocol asks: lines and characters
/// after the previous one, length, type and modifiers.
pub(crate) fn tokens(text: &str, index: Option<&Index>, lines: &Lines<'_>) -> Vec<u32> {
  let mut known = HashMap::new();
  let notes = index.into_iter().flat_map(|index| index.notes().map(move |note| (index, note)));
  for (index, note) in notes.filter(|(_, note)| note.meaning != Meaning::Module) {
    let readonly = if note.meaning == Meaning::Constant { READONLY } else { 0 };
    let library = if note.target.is_none() { DEFAULT_LIBRARY } else { 0 };
    let deprecated = if index.is_deprecated(note) { DEPRECATED } else { 0 };
    known.insert(note.span.offset as usize, (color_of(note.meaning), readonly | library | deprecated));
  }
  let mut painter = Painter { text, known, painted: Vec::new() };
  painter.code(0, None);
  let mut numbers = Vec::new();
  let mut last = lines.position(0);
  for (start, end, color, modifiers) in painter.painted {
    // An editor can refuse a token with several lines.
    let mut from = start;
    for line in text.get(start..end).unwrap_or_default().split_inclusive('\n') {
      let place = lines.position(from);
      let length = lines.length(line.trim_end_matches(['\n', '\r']));
      from += line.len();
      if length == 0 {
        continue;
      }
      let same = place.line == last.line;
      let character = if same { place.character - last.character } else { place.character };
      numbers.extend([place.line - last.line, character, length, color as u32, modifiers]);
      last = place;
    }
  }
  numbers
}

impl<'t> Painter<'t> {
  /// Paints from a byte to the end, or to the `}` that closes a value inside a
  /// text that ends at `limit`. Gives the byte where it stops.
  fn code(&mut self, start: usize, limit: Option<usize>) -> usize {
    let mut lexer = Lexer::new(self.text, 0).keeping_comments();
    let place = peak_source::Span { offset: start as u32, line: 1, column: 1, ..Default::default() };
    lexer.seek(place);
    let mut before: Option<Token<'t>> = None;
    let mut token = lexer.next_or_skip();
    let mut depth = 0usize;
    loop {
      let from = token.span.offset as usize;
      if token.kind == TokenKind::Eof || limit.is_some_and(|limit| from >= limit) {
        return limit.unwrap_or(self.text.len());
      }
      match token.kind {
        TokenKind::OpenBrace => depth += 1,
        TokenKind::CloseBrace if depth == 0 && limit.is_some() => return from,
        TokenKind::CloseBrace => depth = depth.saturating_sub(1),
        _ => {}
      }
      let next = lexer.next_or_skip();
      let to = from + token.span.length as usize;
      let to = limit.map_or(to, |limit| to.min(limit));
      match token.kind {
        TokenKind::Text | TokenKind::LongText if token.error.is_none() => {
          self.quoted(from, to, token.kind == TokenKind::LongText);
        }
        TokenKind::Identifier => {
          let (color, modifiers) = self.name(&token, before.as_ref(), &next);
          self.painted.push((from, to, color, modifiers));
        }
        _ => {
          if let Some(color) = plain(token.kind) {
            self.painted.push((from, to, color, 0));
          }
        }
      }
      before = Some(token);
      token = next;
    }
  }

  /// A text, with the code between its braces.
  fn quoted(&mut self, start: usize, end: usize, long: bool) {
    let bytes = self.text.as_bytes();
    let (mut from, mut at) = (start, start + 1);
    while at + 1 < end {
      let open = if long { bytes[at] == b'$' && bytes[at + 1] == b'{' } else { bytes[at] == b'{' };
      if bytes[at] == b'\\' {
        // `\u{e1}` is not code.
        at = match (bytes[at + 1], self.text.get(at..end).and_then(|rest| rest.find('}'))) {
          (b'u', Some(close)) => at + close + 1,
          _ => at + 2,
        };
      } else if open {
        let code = if long { at + 2 } else { at + 1 };
        self.painted.push((from, code, Color::Text, 0));
        from = self.code(code, Some(end - 1));
        at = from + 1;
      } else {
        at += 1;
      }
    }
    self.painted.push((from, end, Color::Text, 0));
  }

  fn name(&self, token: &Token<'t>, before: Option<&Token<'t>>, next: &Token<'t>) -> (Color, u32) {
    if token.text == "this" {
      return (Color::Keyword, 0);
    }
    if let Some(&known) = self.known.get(&(token.span.offset as usize)) {
      return known;
    }
    let after_dot = before.is_some_and(|before| before.kind == TokenKind::Dot);
    let call = next.kind == TokenKind::OpenParen;
    let color = match token.text {
      _ if before.is_some_and(|before| before.kind == TokenKind::Hash) => Color::Macro,
      _ if after_dot && call => Color::Method,
      _ if after_dot && next.kind != TokenKind::Colon => Color::Property,
      _ if before.is_some_and(|before| before.is_word("fn")) => Color::Function,
      text if is_basic_type(text) => return (Color::Type, DEFAULT_LIBRARY),
      "Some" | "None" | "Ok" | "Err" => return (Color::Variant, DEFAULT_LIBRARY),
      // Any keyword can also be the name of a field.
      text if is_keyword(text) && next.kind != TokenKind::Colon => Color::Keyword,
      text if text.starts_with(|first: char| first.is_ascii_uppercase()) => Color::Type,
      _ if call => Color::Function,
      _ => Color::Variable,
    };
    (color, 0)
  }
}

fn plain(kind: TokenKind) -> Option<Color> {
  use TokenKind as K;
  Some(match kind {
    K::Comment => Color::Comment,
    K::Text | K::LongText | K::Character(_) => Color::Text,
    K::Integer(_) | K::Float(_) => Color::Number,
    K::At => Color::Keyword,
    K::Hash => Color::Macro,
    K::Eof | K::Identifier | K::Label | K::Unknown => return None,
    K::OpenBrace | K::CloseBrace | K::OpenParen | K::CloseParen | K::OpenBracket | K::CloseBracket => {
      return None;
    }
    K::Semicolon | K::Comma | K::Dot | K::Colon => return None,
    _ => Color::Operator,
  })
}

#[cfg(test)]
mod tests {
  use super::{TYPES, tokens};
  use crate::position::{Encoding, Lines};

  fn colors(text: &str) -> Vec<(String, &'static str)> {
    let (mut line, mut character) = (0, 0);
    let numbers = tokens(text, None, &Lines::new(text, Encoding::Utf8));
    let rows: Vec<&str> = text.split('\n').collect();
    let read = |part: &[u32]| {
      character = if part[0] == 0 { character + part[1] } else { part[1] };
      line += part[0];
      let start = character as usize;
      let word = &rows[line as usize][start..start + part[2] as usize];
      (word.to_owned(), TYPES[part[3] as usize])
    };
    numbers.chunks(5).map(read).collect()
  }

  #[test]
  fn without_the_checker() {
    let found = colors("let a = f(\"x {b.c()} y\", 1); // z\n$\nPoint");
    let expected = [
      ("let", "keyword"),
      ("a", "variable"),
      ("=", "operator"),
      ("f", "function"),
      ("\"x {", "string"),
      ("b", "variable"),
      ("c", "method"),
      ("} y\"", "string"),
      ("1", "number"),
      ("// z", "comment"),
      ("Point", "type"),
    ];
    assert_eq!(found, expected.map(|(word, color)| (word.to_owned(), color)));
  }

  #[test]
  fn texts() {
    let expected = [("`a {b}", "string"), ("  ${", "string"), ("c", "variable"), ("}`", "string")];
    assert_eq!(colors("`a {b}\n  ${c}`"), expected.map(|(word, color)| (word.to_owned(), color)));
    assert_eq!(colors(r#""\{a} \u{e1}""#).len(), 1);
    // A text that never ends does not hide the rest.
    assert_eq!(colors("\"a {b\nlet").last().map(|last| last.1), Some("keyword"));
  }
}
