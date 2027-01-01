//! Decides what goes before each token: nothing, a space or a new line.

use peak_syntax::lexer::{Lexer, Token, TokenKind, closes_types};
use peak_syntax::skip_binding;

/// The compiler accepts far less nesting than this.
pub(crate) const MAX_INDENT: usize = 4096;

/// What the tokens written so far say about the next one.
#[derive(Default)]
pub(crate) struct State<'a> {
  /// The last token, which can be a comment.
  pub before: Option<Token<'a>>,
  /// The last token that is not a comment.
  pub code: Option<Token<'a>>,
  pub last_line: u32,
  pub indent: usize,
  pub parentheses: usize,
  /// The parentheses open around each level of braces.
  pub block_parens: Vec<usize>,
  /// The list open at each parenthesis has a value per line.
  pub broken: Vec<bool>,
  /// Broken lists around the token.
  pub lists: usize,
  /// Chains of calls with a dot at the start of a line around the token: the
  /// parentheses and the braces open where each one is.
  pub chains: Vec<(usize, usize)>,
  pub importing: bool,
  /// The names after an `as`, which can be the ones of modules.
  pub modules: Vec<&'a str>,
  /// The indent where each open `<` of type arguments is.
  pub generics: Vec<usize>,
  /// A `<` here opens type arguments.
  pub generic_name: bool,
  /// The previous token is a prefix operator, so a value cannot end at it.
  pub prefix: bool,
  /// The previous token is a name after a dot, even if it is a keyword.
  pub member: bool,
  pub control_word: bool,
  /// The previous words are `if let`.
  pub if_let: bool,
  pub return_type: bool,
  pub struct_word: bool,
  /// The braces of a level belong to the type of an anonymous struct.
  pub shape: Vec<bool>,
  pub declaring: Declaring,
  pub attribute: Attribute,
  /// The previous token closes type arguments.
  pub type_end: bool,
  pub hash: Hash,
  /// Whether each open bracket is one of the data of a macro.
  pub data: Vec<bool>,
  /// The previous token closes an object of a macro, which is a value.
  pub data_end: bool,
  /// Open braces that take the fields of a struct, as in `let { name } = user`.
  pub fields: usize,
  /// The previous token closes the last of them.
  pub fields_end: bool,
  /// The object of a macro at a level of braces starts in the line of its brace.
  pub inline: Vec<bool>,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Declaring {
  #[default]
  No,
  BeforeName,
  AfterName,
}

/// What was before the token: `#`, or the name of a macro.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Hash {
  #[default]
  No,
  BeforeName,
  AfterName,
}

/// Where the token is in `@derive(...)` or `@db.table`, before a type.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Attribute {
  #[default]
  No,
  BeforeName,
  AfterName,
  Inside,
  Closed,
}

/// A minus or an exclamation mark is a prefix unless a value precedes it.
fn ends_value(token: Option<&Token>) -> bool {
  use TokenKind as K;
  let Some(token) = token else { return false };
  match token.kind {
    K::Identifier => {
      let words = ["return", "yield", "fail", "catch", "if", "for", "in", "match", "let", "const"];
      !words.iter().any(|word| token.is_word(word))
    }
    K::Text | K::LongText | K::Integer(_) | K::Float(_) | K::Character(_) => true,
    K::CloseParen | K::CloseBracket | K::CloseBrace | K::Bang | K::Question => true,
    _ => false,
  }
}

/// An operator that cannot start a statement, so the block before it is a value.
fn continues_value(kind: TokenKind) -> bool {
  use TokenKind as K;
  matches!(
    kind,
    K::Equal
      | K::Different
      | K::Less
      | K::LessEqual
      | K::Greater
      | K::GreaterEqual
      | K::And
      | K::Or
      | K::Plus
      | K::Slash
      | K::Percent
  )
}

/// A comment of one line that can have code after it.
fn is_short(token: &Token) -> bool {
  let text = token.text;
  token.kind == TokenKind::Comment
    && text.starts_with("/*")
    && !text.starts_with("/**")
    && !text.contains('\n')
}

/// A comment with `/* */`. If each line starts with a `*`, they go under the
/// first one. The other comments keep their own layout.
fn write_block(output: &mut String, text: &str, indent: usize) {
  let aligned = text.lines().skip(1).all(|line| line.trim_start().starts_with('*'));
  for (number, line) in text.lines().enumerate() {
    if number > 0 {
      output.push('\n');
      if aligned {
        output.extend(std::iter::repeat_n(' ', indent + 1));
      }
    }
    output.push_str(if aligned && number > 0 { line.trim() } else { line.trim_end() });
  }
}

fn needs_space(previous: TokenKind, current: TokenKind) -> bool {
  use TokenKind as K;
  if matches!(
    previous,
    K::At | K::Hash | K::OpenParen | K::OpenBracket | K::Dot | K::Range | K::RangeInclusive | K::Spread
  ) {
    return false;
  }
  match current {
    // A call can follow any value, as in list[0]!(1).
    K::OpenParen => !matches!(
      previous,
      K::Identifier | K::CloseParen | K::CloseBracket | K::Bang | K::Question | K::Integer(_) | K::Float(_)
    ),
    K::Range | K::RangeInclusive | K::Colon => false,
    // Other variants in an arm, as in (.Dot, 1) | (.Line(n), .None).
    K::Dot => matches!(previous, K::Pipe | K::Comma),
    K::Semicolon | K::Comma | K::CloseParen | K::CloseBracket | K::Bang | K::Question => false,
    _ => true,
  }
}

/// Whether the next token that is not a comment is a dot.
fn before_dot(mut lexer: Lexer) -> bool {
  let mut next = lexer.next_token();
  while next.kind == TokenKind::Comment {
    next = lexer.next_token();
  }
  next.kind == TokenKind::Dot
}

/// `if let Some(x)` gets its dot. `if let Color.Red` already has one.
fn lacks_dot(lexer: Lexer, token: &Token) -> bool {
  token.kind == TokenKind::Identifier && !before_dot(lexer)
}

/// What goes before a token.
enum Gap {
  Nothing,
  Space,
  /// A line break without indent, after an attribute.
  Break,
  /// A new line with its indent.
  Line,
  /// A new line that keeps one empty line of the source.
  Paragraph,
}

/// What is known about a token before it is written.
struct Place {
  unary: bool,
  /// A closing brace of a block, not of an import.
  closes_block: bool,
  /// Inside an object of a macro that is in one line.
  in_line: bool,
  /// It starts or ends a list that has a value per line, or is in one.
  list_line: bool,
  /// A dot that continues a chain of calls in its own line.
  chain_line: bool,
}

impl<'a> State<'a> {
  fn previous(&self) -> Option<TokenKind> {
    self.before.map(|token| token.kind)
  }

  /// A `<` after a name opens type arguments unless it compares.
  fn open_angle(&mut self, lexer: Lexer<'a>, token: &Token) {
    use TokenKind as K;
    if token.kind != K::Less || self.previous() != Some(K::Identifier) {
      return;
    }
    let comparison =
      closes_types(lexer, |name| self.modules.contains(&name)).is_none_or(|next| match next.kind {
        K::Text | K::Integer(_) | K::Float(_) | K::Character(_) => true,
        K::Identifier => !next.is_word("for"),
        // The shift of a < b >> c, unless this is Map<string, Option<int>>.
        K::Greater => self.generics.is_empty(),
        _ => false,
      });
    let parameters = self.before.is_some_and(|token| token.is_word("impl"));
    self.generic_name |= parameters || !comparison || self.declaring == Declaring::AfterName;
  }

  /// `{ name, age }` where a variable goes stays in its line.
  fn open_fields(&mut self, mut lexer: Lexer<'a>, token: &Token) {
    use TokenKind as K;
    if token.kind != K::OpenBrace || self.importing {
      return;
    }
    let Some(code) = self.code else { return };
    let declares = !self.member && ["let", "const", "for"].iter().any(|word| code.is_word(word));
    let inside = matches!(code.kind, K::OpenParen | K::OpenBracket | K::Comma)
      && self.data.last() != Some(&true)
      && self.parentheses > self.block_parens.get(self.indent).copied().unwrap_or(0);
    if self.fields > 0 || ((declares || inside) && skip_binding(lexer.next_token(), &mut lexer)) {
      self.fields += 1;
    }
  }

  /// The braces that are not the ones of a block.
  fn in_names(&self) -> bool {
    self.importing || self.fields > 0
  }

  /// Updates the indent and the lists before the token is written.
  fn place(&mut self, lexer: Lexer, token: &Token) -> Place {
    use TokenKind as K;
    let after_value = self.hash == Hash::AfterName || !(self.member || ends_value(self.code.as_ref()));
    let unary = matches!(token.kind, K::Minus | K::Bang | K::Tilde)
      && !self.return_type
      && (self.prefix || after_value);
    let chain_line = self.chain_step(lexer, token);
    // The source decides if an object has a line for each key, as with lists.
    if self.data.last() == Some(&true)
      && self.code.is_some_and(|code| code.kind == K::OpenBrace)
      && let Some(inline) = self.inline.get_mut(self.indent)
    {
      *inline = token.span.line == self.last_line && token.kind != K::Comment;
    }
    let in_line = self.in_line();
    let closing = token.kind == K::CloseBrace;
    if closing && !self.in_names() {
      self.indent = self.indent.saturating_sub(1);
    }
    // A list that starts on a new line keeps one value per line.
    let list_start = self.code.is_some_and(|code| code.kind == K::OpenBracket)
      && token.kind != K::CloseBracket
      && token.span.line > self.last_line;
    if list_start && let Some(broken) = self.broken.get_mut(self.parentheses) {
      *broken = true;
      self.lists += 1;
    }
    let mut in_list = false;
    let mut list_end = false;
    if let Some(broken) = self.broken.get_mut(self.parentheses) {
      in_list = *broken;
      list_end = in_list && token.kind == K::CloseBracket;
      if list_end {
        *broken = false;
        self.lists = self.lists.saturating_sub(1);
      }
    }
    let list_line = list_start || list_end || (in_list && self.previous() == Some(K::Comma));
    Place { unary, closes_block: closing && !self.in_names(), in_line, list_line, chain_line }
  }

  /// The source decides where a chain breaks, as with lists. What is inside its
  /// calls gets its indent too.
  fn chain_step(&mut self, lexer: Lexer, token: &Token) -> bool {
    use TokenKind as K;
    let here = (self.parentheses, self.indent);
    let ends = match token.kind {
      K::Comma => self.generics.is_empty(),
      K::Semicolon | K::OpenBrace | K::CloseBrace | K::CloseParen | K::CloseBracket => true,
      _ => false,
    };
    if ends {
      self.chains.pop_if(|chain| *chain == here);
    }
    let breaks = token.span.line > self.last_line
      && (self.member || ends_value(self.code.as_ref()))
      && (token.kind == K::Dot || (token.kind == K::Comment && before_dot(lexer)));
    if breaks && self.chains.last() != Some(&here) {
      self.chains.push(here);
    }
    breaks
  }

  fn in_line(&self) -> bool {
    self.data.last() == Some(&true) && self.inline.get(self.indent) == Some(&true)
  }

  fn after_block(&self, token: &Token) -> bool {
    use TokenKind as K;
    self.previous() == Some(K::CloseBrace)
      && !self.data_end
      && !self.fields_end
      && !matches!(
        token.kind,
        K::Assign | K::OpenBrace | K::OpenBracket | K::CloseBracket | K::Dot | K::Semicolon | K::CloseParen
      )
      && !matches!(token.kind, K::Comma | K::Bang | K::Question)
      && !continues_value(token.kind)
      && !(!self.generics.is_empty() && token.kind == K::Greater)
      && !token.is_word("else")
  }

  /// True after the comma of a match arm.
  fn next_arm(&self) -> bool {
    self.previous() == Some(TokenKind::Comma)
      && self.fields == 0
      && self.indent > 0
      && self.generics.last().is_none_or(|indent| self.indent > *indent)
      && self.block_parens.get(self.indent) == Some(&self.parentheses)
  }

  fn gap(&self, token: &Token, place: &Place) -> Gap {
    use TokenKind as K;
    let comment = token.kind == K::Comment;
    let previous = self.previous();
    let same_line = previous.is_some() && token.span.line == self.last_line;
    if comment && same_line && !token.text.starts_with("/**") {
      let opened = matches!(previous, Some(K::OpenParen | K::OpenBracket));
      return if opened { Gap::Nothing } else { Gap::Space };
    }
    // Code after `/* */`. What a `/** */` explains goes in its own line.
    if same_line && self.before.is_some_and(|before| is_short(&before)) {
      let closed = matches!(token.kind, K::CloseParen | K::CloseBracket | K::Comma | K::Semicolon);
      return if closed { Gap::Nothing } else { Gap::Space };
    }
    if previous == Some(K::Comment) || comment {
      // The first token of the file only gets the indent.
      return Gap::Paragraph;
    }
    let adjacent = self.before.is_some_and(|before| token.span.offset == before.span.offset + 1);
    if previous == Some(K::Greater)
      && !self.type_end
      && matches!(token.kind, K::Greater | K::GreaterEqual)
      && adjacent
    {
      // Keep the characters of >> and >>= together.
      Gap::Nothing
    } else if self.ends_attribute(token) {
      Gap::Break
    } else if place.list_line || place.chain_line {
      Gap::Line
    } else {
      self.code_gap(token, place)
    }
  }

  fn ends_attribute(&self, token: &Token) -> bool {
    match self.attribute {
      Attribute::Closed => true,
      Attribute::AfterName => !matches!(token.kind, TokenKind::OpenParen | TokenKind::Dot),
      _ => false,
    }
  }

  fn code_gap(&self, token: &Token, place: &Place) -> Gap {
    use TokenKind as K;
    let kind = token.kind;
    let previous = self.previous();
    if self.hash == Hash::AfterName && matches!(kind, K::OpenBracket | K::OpenParen) {
      return Gap::Space;
    }
    let value_bracket =
      kind == K::OpenBracket && (self.type_end || self.member || ends_value(self.before.as_ref()));
    // The position or the brackets of a type next to its value, the arguments of
    // a generic call, prefix operators and empty blocks stay together.
    if value_bracket
      || (self.type_end && kind == K::OpenParen)
      || self.prefix
      || (previous == Some(K::OpenBrace) && (place.closes_block || (self.importing && kind == K::CloseBrace)))
    {
      return Gap::Nothing;
    }
    let ends_statement =
      previous == Some(K::Semicolon) && self.block_parens.get(self.indent) == Some(&self.parentheses);
    let in_block = !self.in_names() && (previous == Some(K::OpenBrace) || self.after_block(token));
    if place.in_line && (place.closes_block || self.next_arm() || previous == Some(K::OpenBrace)) {
      return Gap::Space;
    }
    if place.closes_block || self.next_arm() || ends_statement || in_block {
      return Gap::Paragraph;
    }
    // The type goes after it, as in `Option<readonly int[]>`.
    let after_readonly = self.before.is_some_and(|before| before.is_word("readonly"));
    if after_readonly && matches!(kind, K::Identifier | K::OpenParen) {
      return Gap::Space;
    }
    let in_types = !self.generics.is_empty();
    if in_types
      && (matches!(previous, Some(K::Colon | K::Plus | K::Arrow | K::Bang))
        || matches!(kind, K::Plus | K::Arrow | K::Bang))
    {
      return Gap::Space;
    }
    let nested =
      self.generics.last() == Some(&self.indent) && previous != Some(K::Comma) && kind != K::OpenBrace;
    if (kind == K::Less && self.generic_name) || nested {
      return Gap::Nothing;
    }
    if self.spaced(token, place) { Gap::Space } else { Gap::Nothing }
  }

  fn spaced(&self, token: &Token, place: &Place) -> bool {
    use TokenKind as K;
    let kind = token.kind;
    // `yield* other()`.
    if self.control_word && kind == K::Star {
      return false;
    }
    let previous = self.previous();
    let failure =
      self.return_type && (kind == K::Bang || (previous == Some(K::Bang) && kind == K::OpenParen));
    let prefix =
      place.unary && !matches!(previous, Some(K::OpenParen | K::OpenBracket | K::Range | K::RangeInclusive));
    failure
      || (self.if_let && kind == K::Dot)
      || (previous == Some(K::CloseBrace) && kind == K::OpenParen)
      || prefix
      || previous.is_some_and(|previous| needs_space(previous, kind))
      || (self.control_word && kind == K::OpenParen)
  }

  fn levels(&self) -> usize {
    self.indent + self.lists + self.chains.len()
  }

  fn write(&self, output: &mut String, gap: &Gap, token: &Token) {
    match gap {
      Gap::Nothing => return,
      Gap::Space => return output.push(' '),
      Gap::Break => return output.push('\n'),
      Gap::Line => output.push('\n'),
      Gap::Paragraph => {
        if self.before.is_some() {
          output.push('\n');
          if self.last_line.checked_add(1).is_some_and(|next| token.span.line > next) {
            output.push('\n');
          }
        }
      }
    }
    for _ in 0..self.levels() {
      output.push_str("  ");
    }
  }
}

/// The script with its canonical layout. It has to be checked before: only the
/// errors of the lexer and of the nesting are found here.
pub fn format_script(source: &str) -> Result<String, &'static str> {
  if u32::try_from(source.len()).is_err() {
    return Err("Read error");
  }
  let mut lexer = Lexer::new(source, 0).keeping_comments();
  let mut state = State {
    block_parens: vec![0; MAX_INDENT + 1],
    broken: vec![false; MAX_INDENT + 1],
    shape: vec![false; MAX_INDENT + 1],
    inline: vec![false; MAX_INDENT + 1],
    ..State::default()
  };
  let mut output = String::with_capacity(source.len());
  loop {
    let token = lexer.next_token();
    if let Some(problem) = token.error {
      return Err(problem.message);
    }
    if token.kind == TokenKind::Eof {
      break;
    }
    state.open_angle(lexer, &token);
    if token.is_word("import")
      || (token.kind == TokenKind::OpenBrace && state.before.is_some_and(|before| before.is_word("export")))
    {
      state.importing = true;
    }
    if state.importing && state.before.is_some_and(|before| before.is_word("as")) {
      state.modules.push(token.text);
    }
    state.open_fields(lexer, &token);
    let place = state.place(lexer, &token);
    let gap = state.gap(&token, &place);
    state.write(&mut output, &gap, &token);
    if state.if_let && lacks_dot(lexer, &token) {
      output.push('.');
    }
    // Copy the exact spelling, including quotes, UTF-8 bytes and leading zeros.
    let text = lexer.text_at(token.span).ok_or("Read error")?;
    if token.kind == TokenKind::Comment && text.starts_with("/*") {
      write_block(&mut output, text, 2 * state.levels());
    } else {
      output.push_str(text);
    }
    state.track(token, place.unary)?;
  }
  if state.before.is_some() {
    output.push('\n');
  }
  Ok(output)
}
