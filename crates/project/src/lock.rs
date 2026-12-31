//! Reads and writes peak.lock.

use std::fs;
use std::io;
use std::path::Path;

use peak_source::Result;

use crate::names::{Spec, source_problem};
use crate::reader::Reader;
use crate::report::{name_of, plain};

/// A package of peak.lock. The hash is of the content, see `hash_folder`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Locked {
  pub(crate) source: String,
  pub(crate) commit: String,
  pub(crate) sha: String,
}

#[derive(Default)]
pub(crate) struct Lock {
  pub(crate) items: Vec<Locked>,
}

impl Lock {
  pub(crate) fn find(&self, source: &str) -> Option<&Locked> {
    self.items.iter().find(|item| item.source == source)
  }

  /// The content of the file.
  pub(crate) fn text(&self) -> String {
    let mut text = "# Written by peak. Keep it in git and do not change it.\n".to_owned();
    for item in &self.items {
      let Locked { source, commit, sha } = item;
      text += &format!("\n[\"{source}\"]\ncommit = \"{commit}\"\nsha256 = \"{sha}\"\n");
    }
    text
  }
}

/// One that does not exist is empty. The path is relative to the current folder.
pub(crate) fn read_lock(path: &Path) -> Result<Lock> {
  match fs::read(path) {
    Ok(text) => parse(&name_of(path), &text),
    Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Lock::default()),
    Err(_) => Err(plain(name_of(path), "C335", "Cannot read this file")),
  }
}

fn parse(path: &str, text: &[u8]) -> Result<Lock> {
  let mut reader = Reader::new(path, text)?;
  let mut lock = Lock::default();
  loop {
    reader.skip_lines();
    if reader.peek().is_none() {
      return Ok(lock);
    }
    read_locked(&mut reader, &mut lock)?;
  }
}

fn is_hash(text: &[u8], length: usize) -> bool {
  text.len() == length && text.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

fn read_locked(reader: &mut Reader, lock: &mut Lock) -> Result<()> {
  let start = reader.at;
  reader.expect(b'[', "Expected a package between brackets")?;
  let source = reader.text()?;
  reader.expect(b']', "Expected ']'")?;
  reader.end_line()?;
  let github = matches!(Spec::of(&source.text), Some(Spec::Github(_)));
  if !github || source_problem(&source.text, true).is_some() {
    return reader.wrong(source.span, "Expected \"github:user/name@version\"");
  }
  let (mut commit, mut sha) = (None, None);
  let one = "A package has one commit and one sha256";
  loop {
    reader.skip_lines();
    if matches!(reader.peek(), None | Some(b'[')) {
      break;
    }
    let key = reader.name()?;
    reader.skip_spaces();
    reader.expect(b'=', "Expected '='")?;
    reader.skip_spaces();
    let value = reader.text()?;
    reader.end_line()?;
    let (field, is_sha) = match key.text.as_slice() {
      b"commit" => (&mut commit, false),
      b"sha256" => (&mut sha, true),
      _ => return reader.wrong(key.span, one),
    };
    if field.is_some() {
      return reader.wrong(key.span, one);
    }
    if !is_hash(&value.text, 64) && (is_sha || !is_hash(&value.text, 40)) {
      return reader.wrong(value.span, "This is not a hash");
    }
    *field = Some(String::from_utf8_lossy(&value.text).into_owned());
  }
  let (Some(commit), Some(sha)) = (commit, sha) else { return reader.wrong(start, one) };
  let text = String::from_utf8_lossy(&source.text).into_owned();
  if lock.find(&text).is_some() {
    return reader.wrong(source.span, "This package is repeated");
  }
  lock.items.push(Locked { source: text, commit, sha });
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::parse;

  #[test]
  fn read_what_it_writes() {
    let text =
      format!("[\"github:a/b@1.0.0\"]\ncommit = \"{}\"\nsha256 = \"{}\"\n", "a".repeat(40), "b".repeat(64));
    let lock = parse("peak.lock", text.as_bytes()).unwrap();
    let again = parse("peak.lock", lock.text().as_bytes()).unwrap();
    assert_eq!(again.items, lock.items);
    let twice = text.repeat(2);
    let error = parse("peak.lock", twice.as_bytes()).err().unwrap();
    assert_eq!(error.to_string(), "peak.lock:4:2: error[C335]: This package is repeated");
  }
}
