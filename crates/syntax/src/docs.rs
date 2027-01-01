//! The comments that explain a declaration, with the format of JSDoc:
//!
//! ```text
//! /**
//!  * Finds a user.
//!  *
//!  * @param id - The number of the user.
//!  * @deprecated Use `find` instead.
//!  */
//! ```

#[cfg(test)]
mod tests;

use peak_source::Span;

use crate::lexer::{Lexer, Token, TokenKind};

/// Words that can go before the name of a declaration.
const BEFORE_NAME: [&str; 20] = [
  "async",
  "gen",
  "parallel",
  "const",
  "decorator",
  "enum",
  "export",
  "fn",
  "impl",
  "interface",
  "let",
  "macro",
  "native",
  "private",
  "public",
  "readonly",
  "record",
  "static",
  "struct",
  "type",
];

/// A declaration with a comment before it.
#[derive(Clone, Copy, Debug)]
pub struct Documented<'t> {
  pub name: Span,
  /// The type of a method or a field. Empty if it has none.
  pub owner: &'t str,
  pub comment: Token<'t>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagKind {
  Parameter,
  TypeParameter,
  Returns,
  Deprecated,
  Example,
  See,
  Since,
  /// JSDoc has more, which mean nothing here.
  Other,
}

#[derive(Clone, Debug)]
pub struct Tag {
  pub kind: TagKind,
  /// The parameter that it explains, or the tag itself if its kind is `Other`.
  pub name: String,
  /// Where the name is. Without one, where the tag is.
  pub span: Span,
  /// In Markdown.
  pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Doc {
  /// What goes before the tags, in Markdown.
  pub text: String,
  pub tags: Vec<Tag>,
}

/// The declarations of a file that have a comment with `/** */`.
pub fn documented(text: &str) -> Vec<Documented<'_>> {
  let mut found = Vec::new();
  if !text.contains("/**") {
    return found;
  }
  let mut lexer = Lexer::new(text, 0).keeping_comments();
  let (mut comment, mut depth) = (None, 0usize);
  // The type parameters between `impl` and the name of the type.
  let mut angles = 0usize;
  let (mut before, mut owner) = (None, "");
  loop {
    let token = lexer.next_or_skip();
    match token.kind {
      TokenKind::Eof => return found,
      TokenKind::Comment => {
        if is_doc(token.text) {
          comment = Some(token);
        }
        continue;
      }
      TokenKind::OpenBrace => depth += 1,
      TokenKind::CloseBrace => depth = depth.saturating_sub(1),
      TokenKind::Less if angles > 0 || before == Some("impl") => angles += 1,
      TokenKind::Greater => angles = angles.saturating_sub(1),
      TokenKind::Identifier if depth == 0 && angles == 0 => {
        if matches!(before, Some("struct" | "record" | "enum" | "interface" | "impl" | "macro" | "for")) {
          owner = token.text;
        }
        before = Some(token.text);
      }
      _ => {}
    }
    if let Some(comment) = comment.take()
      && let Some((name, target)) = declared(lexer, token)
    {
      let owner = if depth > 0 { owner } else { target };
      found.push(Documented { name: name.span, owner, comment });
    }
  }
}

fn is_doc(comment: &str) -> bool {
  let rest = comment.strip_prefix("/**");
  rest.is_some_and(|rest| !rest.starts_with(['*', '/']))
}

/// The name of the declaration that starts at a token, and the type before it
/// in `fn User.greet`.
fn declared<'t>(lexer: Lexer<'t>, mut token: Token<'t>) -> Option<(Token<'t>, &'t str)> {
  let mut lexer = lexer.skipping_comments();
  let mut method = false;
  loop {
    let next = lexer.next_or_skip();
    match token.kind {
      // `@derive(...)` or `@db.column`. `next` is its name.
      TokenKind::At => token = after_attribute(&mut lexer),
      // A field can have the name of a keyword.
      TokenKind::Identifier if next.kind == TokenKind::Identifier && BEFORE_NAME.contains(&token.text) => {
        method = token.text == "fn";
        token = next;
      }
      TokenKind::Identifier if method && next.kind == TokenKind::Dot => {
        let name = lexer.next_or_skip();
        return (name.kind == TokenKind::Identifier).then_some((name, token.text));
      }
      TokenKind::Identifier => return Some((token, "")),
      _ => return None,
    }
  }
}

/// The token after an attribute, whose name was already read.
fn after_attribute<'t>(lexer: &mut Lexer<'t>) -> Token<'t> {
  let mut token = lexer.next_or_skip();
  while token.kind == TokenKind::Dot {
    lexer.next_or_skip();
    token = lexer.next_or_skip();
  }
  let mut open = 0u32;
  loop {
    match token.kind {
      TokenKind::OpenParen => open += 1,
      TokenKind::CloseParen if open > 0 => open -= 1,
      TokenKind::Eof => return token,
      _ => {}
    }
    let closed = token.kind == TokenKind::CloseParen && open == 0;
    if open == 0 && !closed {
      return token;
    }
    token = lexer.next_or_skip();
    if closed {
      return token;
    }
  }
}

fn kind_of(tag: &str) -> TagKind {
  match tag {
    "param" | "arg" | "argument" => TagKind::Parameter,
    "typeParam" | "template" => TagKind::TypeParameter,
    "returns" | "return" => TagKind::Returns,
    "deprecated" => TagKind::Deprecated,
    "example" => TagKind::Example,
    "see" => TagKind::See,
    "since" => TagKind::Since,
    _ => TagKind::Other,
  }
}

impl Documented<'_> {
  pub fn doc(&self) -> Doc {
    Doc::new(&self.comment)
  }
}

impl Doc {
  fn new(comment: &Token<'_>) -> Self {
    let mut doc = Self::default();
    let mut place = comment.span;
    let mut fenced = false;
    let body = comment.text.strip_suffix("*/").unwrap_or(comment.text);
    for (number, whole) in body.split('\n').enumerate() {
      let start = place;
      place.offset += whole.len() as u32 + 1;
      place.line += 1;
      place.column = 1;
      let line = match number {
        0 => whole.strip_prefix("/**").unwrap_or(whole),
        _ => {
          let line = whole.trim_start();
          line.strip_prefix('*').unwrap_or(line)
        }
      };
      let line = line.strip_prefix(' ').unwrap_or(line).trim_end();
      let written = line.trim_start();
      fenced ^= written.starts_with("```");
      let inside = matches!(doc.tags.last(), Some(tag) if tag.kind == TagKind::Example);
      if !fenced && let Some(tag) = written.strip_prefix('@') {
        let length = tag.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(tag.len());
        let (name, rest) = tag.split_at(length);
        // An example can have a line with `@derive(...)`.
        if length > 0 && !(inside && rest.starts_with('(')) {
          let at = |part: &str, length: usize| {
            let skipped = (part.as_ptr() as usize).saturating_sub(whole.as_ptr() as usize) as u32;
            Span {
              offset: start.offset + skipped,
              column: start.column + skipped,
              length: length as u32,
              ..start
            }
          };
          doc.tags.push(read_tag(name, rest, at(written, length + 1), at));
          continue;
        }
      }
      let text = doc.tags.last_mut().map_or(&mut doc.text, |tag| &mut tag.text);
      text.push('\n');
      text.push_str(line);
    }
    tidy(&mut doc.text);
    doc.tags.iter_mut().for_each(|tag| tidy(&mut tag.text));
    doc
  }

  pub fn find(&self, kind: TagKind) -> Option<&Tag> {
    self.tags.iter().find(|tag| tag.kind == kind)
  }

  pub fn parameter(&self, name: &str) -> Option<&str> {
    let found = self.tags.iter().find(|tag| tag.kind == TagKind::Parameter && tag.name == name);
    found.map(|tag| &*tag.text)
  }
}

/// What follows the name of a tag in its first line.
fn read_tag(name: &str, rest: &str, whole: Span, at: impl Fn(&str, usize) -> Span) -> Tag {
  let kind = kind_of(name);
  let mut rest = rest.trim_start();
  // JSDoc writes the types here. In Peak they are in the code.
  if rest.starts_with('{')
    && !rest.starts_with("{@")
    && matches!(kind, TagKind::Parameter | TagKind::Returns | TagKind::TypeParameter)
  {
    rest = rest.split_once('}').map_or("", |(_, rest)| rest.trim_start());
  }
  if !matches!(kind, TagKind::Parameter | TagKind::TypeParameter) {
    let name = if kind == TagKind::Other { name } else { "" };
    return Tag { kind, name: name.to_owned(), span: whole, text: rest.to_owned() };
  }
  let length = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(rest.len());
  let (name, text) = rest.split_at(length);
  let span = if length > 0 { at(name, length) } else { whole };
  let text = text.trim_start();
  let text = text.strip_prefix('-').unwrap_or(text).trim_start();
  Tag { kind, name: name.to_owned(), span, text: text.to_owned() }
}

/// Without empty lines around it, and with the links as Markdown.
fn tidy(text: &mut String) {
  let start = text.len() - text.trim_start_matches(['\n', '\r']).len();
  let mut rest = text.get(start..).unwrap_or_default().trim_end();
  let mut tidied = String::with_capacity(rest.len());
  while let Some((before, link)) = rest.split_once("{@link ") {
    let Some((link, after)) = link.split_once('}') else { break };
    tidied.push_str(before);
    let (target, label) = link.trim().split_once(['|', ' ']).unwrap_or((link.trim(), ""));
    tidied.push_str(&match (target.contains("://"), label.trim()) {
      (true, "") => format!("<{target}>"),
      (true, label) => format!("[{label}]({target})"),
      (false, "") => format!("`{target}`"),
      (false, label) => format!("`{label}`"),
    });
    rest = after;
  }
  tidied.push_str(rest);
  *text = tidied;
}
