//! What the editor shows about a name.

use peak_check::{Meaning, Note};
use peak_syntax::lexer::{Lexer, TokenKind};

use crate::documents::Documents;
use crate::index::{Index, text_of};

/// A longer declaration only shows its first line.
const MOST_LINES: usize = 25;

/// A declaration as the program writes it, and the comment before it.
pub(crate) struct Description {
  pub code: String,
  pub comment: String,
}

/// In Markdown.
pub(crate) fn hover(index: &Index, note: &Note, documents: &Documents) -> Option<String> {
  if note.meaning == Meaning::Module {
    return Some(format!("`{}`", index.file(note.target?)?));
  }
  let Description { code, comment } = describe(index, note, documents)?;
  let space = if comment.is_empty() { "" } else { "\n\n" };
  Some(format!("```peak\n{code}\n```{space}{comment}"))
}

pub(crate) fn describe(index: &Index, note: &Note, documents: &Documents) -> Option<Description> {
  let target = note.target.and_then(|target| Some((index.file(target)?, target.offset as usize)));
  let source = target.as_ref().and_then(|(file, _)| text_of(file, documents));
  let declared = source.as_deref().zip(target.as_ref().map(|(_, offset)| *offset));
  let (name, detail) = (&*note.name, &*note.detail);
  let typed = |start: &str| match detail {
    "" | "?" => format!("{start}{name}"),
    _ => format!("{start}{name}: {detail}"),
  };
  let code = match note.meaning {
    Meaning::Module => return None,
    Meaning::Variable => typed("let "),
    Meaning::Constant => typed("const "),
    Meaning::Parameter => typed(""),
    Meaning::Field if detail.is_empty() => declared.map(|(text, at)| line_of(text, at))?,
    Meaning::Field => typed(""),
    Meaning::Variant if detail.is_empty() => declared.map(|(text, at)| line_of(text, at))?,
    Meaning::Variant => format!("{name}({detail})"),
    Meaning::TypeParameter => format!("type {name}"),
    _ => match declared {
      Some((text, at)) => declaration(text, at, matches!(note.meaning, Meaning::Function | Meaning::Method)),
      None => format!("{name}{detail}"),
    },
  };
  let comment = declared.map(|(text, at)| comment_before(text, at)).unwrap_or_default();
  Some(Description { code, comment })
}

fn line_start(text: &str, at: usize) -> usize {
  text.get(..at).and_then(|before| before.rfind('\n')).map_or(0, |found| found + 1)
}

/// A member of a type without its comma.
fn line_of(text: &str, at: usize) -> String {
  let line = text.get(line_start(text, at)..).and_then(|rest| rest.lines().next()).unwrap_or_default();
  let line = line.split_once("//").map_or(line, |(code, _)| code);
  line.trim().trim_end_matches(',').to_owned()
}

/// A function until its body, or a whole type.
fn declaration(text: &str, at: usize, function: bool) -> String {
  let start = line_start(text, at);
  // Something else can be before it in the same line.
  let before = text.get(start..at).unwrap_or_default();
  let start = before.rfind(['{', '}', ';']).map_or(start, |found| start + found + 1);
  let rest = text.get(start..).unwrap_or_default();
  let mut lexer = Lexer::new(rest, 0);
  let (mut depth, mut end) = (0usize, rest.len());
  loop {
    let token = lexer.next_token();
    let after = (token.span.offset + token.span.length) as usize;
    match token.kind {
      _ if token.error.is_some() => break,
      TokenKind::Eof => break,
      TokenKind::OpenBrace if function && depth == 0 => {
        end = token.span.offset as usize;
        break;
      }
      TokenKind::OpenParen | TokenKind::OpenBrace | TokenKind::OpenBracket => depth += 1,
      TokenKind::CloseParen | TokenKind::CloseBrace | TokenKind::CloseBracket => {
        depth = depth.saturating_sub(1);
        if depth == 0 && token.kind == TokenKind::CloseBrace {
          end = after;
          break;
        }
      }
      TokenKind::Semicolon if depth == 0 => {
        end = token.span.offset as usize;
        break;
      }
      _ => {}
    }
  }
  let code = rest.get(..end).unwrap_or_default().trim_end();
  let margin = code.len() - code.trim_start().len();
  let margin = code.get(..margin).unwrap_or_default();
  let lines = code.lines().map(|line| line.strip_prefix(margin).unwrap_or(line));
  match code.lines().count() > MOST_LINES {
    true => lines.take(1).map(|line| format!("{line} ... }}")).collect(),
    false => lines.collect::<Vec<_>>().join("\n"),
  }
}

/// The lines with `//` that are just before a declaration.
fn comment_before(text: &str, at: usize) -> String {
  let before = text.get(..line_start(text, at)).unwrap_or_default();
  let mut lines = Vec::new();
  for line in before.lines().rev() {
    let line = line.trim();
    if line.starts_with('@') && lines.is_empty() {
      continue;
    }
    let Some(comment) = line.strip_prefix("//") else { break };
    lines.push(comment.strip_prefix(' ').unwrap_or(comment));
  }
  lines.reverse();
  lines.join("\n")
}

#[cfg(test)]
mod tests {
  use super::{comment_before, declaration, line_of};

  #[test]
  fn declarations() {
    let text =
      "// One\n// two\n  fn a(x: int = f({ 1 }),\n    y: int) -> int {\n  }\nstruct P {\n  x: int, // X\n}\n";
    let at = |word: &str| text.find(word).unwrap();
    assert_eq!(declaration(text, at("a("), true), "fn a(x: int = f({ 1 }),\n  y: int) -> int");
    assert_eq!(comment_before(text, at("a(")), "One\ntwo");
    assert_eq!(declaration(text, at("P"), false), "struct P {\n  x: int, // X\n}");
    assert_eq!(comment_before(text, at("P")), "");
    assert_eq!(line_of(text, at("x: int, ")), "x: int");
    assert_eq!(declaration("fn a(", 3, true), "fn a(");
    assert_eq!(declaration("impl P { fn a() -> int; }", 12, true), "fn a() -> int");
  }
}
