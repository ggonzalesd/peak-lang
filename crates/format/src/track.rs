//! What each written token changes for the next ones.

use peak_syntax::lexer::{Token, TokenKind};

use crate::layout::{Attribute, Declaring, Hash, MAX_INDENT, State};

impl<'a> State<'a> {
  pub(crate) fn track(&mut self, token: Token<'a>, unary: bool) -> Result<(), &'static str> {
    use TokenKind as K;
    self.attribute_step(&token);
    self.data_step(&token);
    self.return_type_step(&token);
    let anonymous = self.struct_word;
    self.struct_word = token.is_word("struct") || token.is_word("record");
    self.declaring_step(&token);
    match token.kind {
      K::OpenParen | K::OpenBracket => self.parentheses += 1,
      K::CloseParen | K::CloseBracket => self.parentheses = self.parentheses.saturating_sub(1),
      K::OpenBrace if !self.importing && self.fields == 0 => self.open_block(anonymous)?,
      K::Semicolon => {
        self.importing = false;
        self.return_type = false;
      }
      _ => {}
    }
    self.fields_end = self.fields > 0 && token.kind == K::CloseBrace;
    self.fields -= usize::from(self.fields_end);
    self.angle_step(&token)?;
    self.generic_name = token.is_word("Option") || token.is_word("Result");
    let words =
      ["let", "const", "in", "if", "for", "return", "yield", "fail", "catch", "match", "async", "readonly"];
    self.control_word = words.iter().any(|word| token.is_word(word));
    self.prefix = unary;
    self.member = self.before.is_some_and(|before| before.kind == K::Dot) && token.kind == K::Identifier;
    if token.kind != K::Comment {
      self.if_let = token.is_word("let") && self.code.is_some_and(|code| code.is_word("if"));
      self.code = Some(token);
    }
    self.last_line = token.span.line;
    // A text between backticks and a comment can have several lines.
    if matches!(token.kind, K::LongText | K::Comment) {
      self.last_line += token.text.bytes().filter(|c| *c == b'\n').count() as u32;
    }
    self.before = Some(token);
    Ok(())
  }

  /// The brackets that a macro reads, and the ones inside them that are not in
  /// an expression.
  fn data_step(&mut self, token: &Token) {
    use TokenKind as K;
    let follows = self.code.is_some_and(|code| matches!(code.kind, K::Colon | K::Comma | K::OpenBracket));
    match token.kind {
      K::OpenBrace | K::OpenBracket => {
        let data = self.hash == Hash::AfterName || (follows && self.data.last() == Some(&true));
        self.data.push(data);
      }
      K::OpenParen => self.data.push(false),
      _ => {}
    }
    let closes = matches!(token.kind, K::CloseBrace | K::CloseBracket | K::CloseParen);
    self.data_end = closes && self.data.pop() == Some(true);
    self.hash = match (self.hash, token.kind) {
      (_, K::Hash) => Hash::BeforeName,
      (Hash::BeforeName, K::Identifier) => Hash::AfterName,
      // The name can be `data.json`.
      (Hash::AfterName, K::Dot) => Hash::BeforeName,
      _ => Hash::No,
    };
  }

  fn attribute_step(&mut self, token: &Token) {
    use TokenKind as K;
    self.attribute = match (self.attribute, token.kind) {
      (_, K::At) if self.indent == 0 && self.parentheses == 0 => Attribute::BeforeName,
      (Attribute::BeforeName, K::Identifier) => Attribute::AfterName,
      (Attribute::AfterName, K::Dot) => Attribute::BeforeName,
      (Attribute::AfterName, K::OpenParen) => Attribute::Inside,
      (Attribute::Inside, K::CloseParen) if self.parentheses == 1 => Attribute::Closed,
      (Attribute::Inside, _) => Attribute::Inside,
      _ => Attribute::No,
    };
  }

  fn return_type_step(&mut self, token: &Token) {
    use TokenKind as K;
    // The one of a type argument ends with it, as in get<fn() -> int>()!.
    if token.kind == K::Arrow && self.generics.is_empty() {
      self.return_type = true;
    }
    let body = token.kind == K::OpenBrace && !self.struct_word;
    if body || matches!(token.kind, K::Assign | K::FatArrow) {
      self.return_type = false;
    }
    let shape = self.shape.get(self.indent + 1).copied().unwrap_or(false);
    if token.kind == K::CloseBrace && !self.importing && self.fields == 0 && !shape {
      self.return_type = false;
    }
  }

  fn declaring_step(&mut self, token: &Token) {
    use TokenKind as K;
    let keywords = ["fn", "record", "enum", "interface", "type", "impl"];
    if self.struct_word || keywords.iter().any(|word| token.is_word(word)) {
      self.declaring = Declaring::BeforeName;
    } else if self.declaring != Declaring::No && token.kind == K::Identifier {
      self.declaring = Declaring::AfterName;
    } else if !matches!(token.kind, K::Less | K::Greater | K::Comma | K::OpenBracket | K::CloseBracket) {
      self.declaring = Declaring::No;
    }
  }

  fn open_block(&mut self, anonymous: bool) -> Result<(), &'static str> {
    if self.indent == MAX_INDENT {
      return Err("Block nesting limit exceeded");
    }
    self.indent += 1;
    if let Some(parens) = self.block_parens.get_mut(self.indent) {
      *parens = self.parentheses;
    }
    if let Some(shape) = self.shape.get_mut(self.indent) {
      *shape = anonymous;
    }
    Ok(())
  }

  fn angle_step(&mut self, token: &Token) -> Result<(), &'static str> {
    if self.generic_name && token.kind == TokenKind::Less {
      if self.generics.len() == MAX_INDENT {
        return Err("Type nesting limit exceeded");
      }
      self.generics.push(self.indent);
    }
    self.type_end = token.kind == TokenKind::Greater && self.generics.pop().is_some();
    Ok(())
  }
}
