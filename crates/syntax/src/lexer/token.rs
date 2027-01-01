//! The tokens of the language.

use peak_source::Span;

/// The lexer never joins the characters of `>>` because they can also close two
/// type arguments. The parser does it where a type cannot appear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TokenKind {
  Eof,
  Identifier,
  /// A loop label. Its text has no apostrophe.
  Label,
  /// Between double quotes.
  Text,
  /// Between backticks.
  LongText,
  Integer(u64),
  Float(f64),
  Character(char),
  Comment,
  /// A byte that cannot start a token. Always an error.
  Unknown,
  OpenBrace,
  CloseBrace,
  OpenParen,
  CloseParen,
  OpenBracket,
  CloseBracket,
  Semicolon,
  Comma,
  Dot,
  Star,
  Plus,
  Minus,
  Assign,
  Bang,
  Colon,
  Less,
  Greater,
  Question,
  Slash,
  Percent,
  Ampersand,
  Pipe,
  Caret,
  Tilde,
  At,
  Arrow,
  FatArrow,
  Equal,
  Different,
  LessEqual,
  GreaterEqual,
  Range,
  RangeInclusive,
  /// `...`
  Spread,
  And,
  Or,
  AddAssign,
  SubtractAssign,
  MultiplyAssign,
  DivideAssign,
  RemainderAssign,
  AndAssign,
  OrAssign,
  XorAssign,
  ShiftLeft,
  ShiftLeftAssign,
  ShiftRight,
  ShiftRightAssign,
}

impl TokenKind {
  /// The kind of punctuation of one byte.
  pub(super) fn single(byte: u8) -> Option<Self> {
    Some(match byte {
      b'{' => Self::OpenBrace,
      b'}' => Self::CloseBrace,
      b'(' => Self::OpenParen,
      b')' => Self::CloseParen,
      b'[' => Self::OpenBracket,
      b']' => Self::CloseBracket,
      b';' => Self::Semicolon,
      b',' => Self::Comma,
      b'.' => Self::Dot,
      b'*' => Self::Star,
      b'+' => Self::Plus,
      b'-' => Self::Minus,
      b'=' => Self::Assign,
      b'!' => Self::Bang,
      b':' => Self::Colon,
      b'<' => Self::Less,
      b'>' => Self::Greater,
      b'?' => Self::Question,
      b'/' => Self::Slash,
      b'%' => Self::Percent,
      b'&' => Self::Ampersand,
      b'|' => Self::Pipe,
      b'^' => Self::Caret,
      b'~' => Self::Tilde,
      b'@' => Self::At,
      _ => return None,
    })
  }
}

/// Why the text of a token is wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LexError {
  pub code: &'static str,
  pub message: &'static str,
}

/// A wrong token keeps the kind that it started as, because the parser can look
/// at it before it reports the error.
#[derive(Clone, Copy, Debug)]
pub struct Token<'a> {
  pub kind: TokenKind,
  pub span: Span,
  /// The name, the text between quotes or the comment. Empty in other tokens.
  /// Texts keep their escapes and interpolations for the parser.
  pub text: &'a str,
  pub error: Option<LexError>,
}

impl Token<'_> {
  /// True for this name, which can be a keyword.
  pub fn is_word(&self, word: &str) -> bool {
    self.kind == TokenKind::Identifier && self.text == word
  }
}
