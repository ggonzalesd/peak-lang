//! What the editor shows about a name.

use peak_check::{Meaning, Note};
use peak_source::Span;
use peak_syntax::lexer::{Lexer, TokenKind};

use crate::index::Index;

/// A longer declaration only shows its first line.
const MOST_LINES: usize = 25;

/// In Markdown.
pub(crate) fn hover(index: &Index, note: &Note) -> Option<String> {
  if note.meaning == Meaning::Module {
    return Some(format!("`{}`", index.file(note.target?)?));
  }
  let (code, comment) = (describe(index, note)?, index.explain(note));
  let space = if comment.is_empty() { "" } else { "\n\n" };
  Some(format!("```peak\n{code}\n```{space}{comment}"))
}

/// A declaration as the program writes it.
pub(crate) fn describe(index: &Index, note: &Note) -> Option<String> {
  let text = |target: Span| index.tree.texts.get(target.file as usize).map(|text| (&**text, target));
  let declared = note.target.and_then(text).map(|(text, target)| (text, target.offset as usize));
  let (name, detail) = (&*note.name, &*note.detail);
  let typed = |start: &str| match detail {
    "" | "?" => format!("{start}{name}"),
    _ => format!("{start}{name}: {detail}"),
  };
  Some(match note.meaning {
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
  })
}

/// Where the first token at or after a byte starts.
fn code_start(text: &str, at: usize) -> usize {
  let rest = text.get(at..).unwrap_or_default();
  at + Lexer::new(rest, 0).next_or_skip().span.offset as usize
}

fn line_start(text: &str, at: usize) -> usize {
  text.get(..at).and_then(|before| before.rfind('\n')).map_or(0, |found| found + 1)
}

/// A member of a type without its comma.
fn line_of(text: &str, at: usize) -> String {
  let line = text.get(code_start(text, line_start(text, at))..).and_then(|rest| rest.lines().next());
  let line = line.unwrap_or_default();
  let mut lexer = Lexer::new(line, 0);
  let mut end = 0;
  loop {
    let token = lexer.next_token();
    if token.kind == TokenKind::Eof || token.error.is_some() {
      break;
    }
    if token.kind != TokenKind::Comma {
      end = (token.span.offset + token.span.length) as usize;
    }
  }
  line.get(..end).unwrap_or_default().to_owned()
}

/// A function until its body, or a whole type.
fn declaration(text: &str, at: usize, function: bool) -> String {
  let start = line_start(text, at);
  // Something else can be before it in the same line.
  let before = text.get(start..at).unwrap_or_default();
  let start = before.rfind(['{', '}', ';']).map_or(start, |found| start + found + 1);
  let start = match code_start(text, start) {
    // The spaces before it are the margin of the other lines.
    first if text.get(start..first).is_some_and(|before| before.trim().is_empty()) => start,
    first => first,
  };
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

#[cfg(test)]
mod tests {
  use super::{declaration, line_of};

  #[test]
  fn declarations() {
    let text =
      "// One\n// two\n  fn a(x: int = f({ 1 }),\n    y: int) -> int {\n  }\nstruct P {\n  x: int, // X\n}\n";
    let at = |word: &str| text.find(word).unwrap();
    assert_eq!(declaration(text, at("a("), true), "fn a(x: int = f({ 1 }),\n  y: int) -> int");
    assert_eq!(declaration(text, at("P"), false), "struct P {\n  x: int, // X\n}");
    assert_eq!(line_of(text, at("x: int, ")), "x: int");
    assert_eq!(line_of("struct P { /** A */\n /** B */ x: int /* c */, // D", 32), "x: int");
    assert_eq!(declaration("/** A */ fn a() {}", 12, true), "fn a()");
    assert_eq!(declaration("fn a(", 3, true), "fn a(");
    assert_eq!(declaration("impl P { fn a() -> int; }", 12, true), "fn a() -> int");
  }
}
