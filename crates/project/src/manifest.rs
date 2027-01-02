//! Reads a peak.toml.

use std::fs;
use std::path::{Path, PathBuf};

use peak_source::{Result, Span};

use crate::checks;
use crate::names::is_word;
use crate::reader::{Reader, Word};
use crate::report::{name_of, plain};

pub(crate) enum Value {
  Text(Word),
  List(Vec<Word>),
}

pub(crate) struct Entry {
  /// Such as "catalogs.old".
  pub(crate) table: Vec<u8>,
  pub(crate) key: Word,
  pub(crate) value: Value,
}

impl Entry {
  pub(crate) fn text(&self) -> Option<&Word> {
    match &self.value {
      Value::Text(word) => Some(word),
      Value::List(_) => None,
    }
  }
}

pub(crate) struct Header {
  pub(crate) table: Vec<u8>,
  pub(crate) span: Span,
}

pub(crate) struct Manifest {
  /// Relative to the current folder.
  pub(crate) file: PathBuf,
  /// Shown in errors.
  pub(crate) path: String,
  /// Absolute.
  pub(crate) folder: PathBuf,
  pub(crate) headers: Vec<Header>,
  pub(crate) entries: Vec<Entry>,
  /// None without a [package].
  pub(crate) name: Option<String>,
}

impl Manifest {
  pub(crate) fn header(&self, table: &[u8]) -> Option<&Header> {
    self.headers.iter().find(|header| header.table == table)
  }

  pub(crate) fn find(&self, table: &[u8], key: &[u8]) -> Option<&Entry> {
    self.entries.iter().find(|entry| entry.table == table && entry.key.text == key)
  }

  pub(crate) fn find_text(&self, table: &[u8], key: &[u8]) -> Option<&Word> {
    self.find(table, key).and_then(Entry::text)
  }

  pub(crate) fn is_workspace(&self) -> bool {
    self.header(b"workspace").is_some()
  }
}

/// Reads and checks a peak.toml. The file is relative to the current folder.
pub(crate) fn read_manifest(folder: &Path, file: PathBuf) -> Result<Manifest> {
  let path = name_of(&file);
  let Ok(text) = fs::read(&file) else { return Err(plain(path, "C335", "Cannot read this file")) };
  parse(folder, file, &text)
}

fn parse(folder: &Path, file: PathBuf, text: &[u8]) -> Result<Manifest> {
  let path = name_of(&file);
  let mut reader = Reader::new(&path, text)?;
  let mut manifest = Manifest {
    file,
    path: path.clone(),
    folder: folder.to_path_buf(),
    headers: Vec::new(),
    entries: Vec::new(),
    name: None,
  };
  let mut table = Vec::new();
  loop {
    reader.skip_lines();
    match reader.peek() {
      None => break,
      Some(b'[') => table = read_header(&mut reader, &mut manifest)?,
      Some(_) => read_entry(&mut reader, &mut manifest, &table)?,
    }
  }
  if manifest.name.is_none()
    && let Some(package) = manifest.header(b"package")
  {
    return reader.wrong(package.span, "[package] needs a name");
  }
  if let Some(workspace) = manifest.header(b"workspace")
    && manifest.find(b"workspace", b"members").is_none()
  {
    return reader.wrong(workspace.span, "[workspace] needs members, as in members = [\"packages/*\"]");
  }
  check_libraries(&reader, &manifest)?;
  Ok(manifest)
}

fn check_libraries(reader: &Reader, manifest: &Manifest) -> Result<()> {
  for header in manifest.headers.iter().filter(|header| header.table.starts_with(b"native.")) {
    let count = manifest.entries.iter().filter(|entry| entry.table == header.table).count();
    if count == 0 {
      return reader.wrong(header.span, "Write where the library is, as in system = \"libsqlite3.so.0\"");
    }
    if count > 1 && manifest.find(&header.table, b"system").is_some() {
      let message = "A library is of the system or of this package, so 'system' goes alone";
      return reader.wrong(header.span, message);
    }
  }
  Ok(())
}

fn read_header(reader: &mut Reader, manifest: &mut Manifest) -> Result<Vec<u8>> {
  let start = reader.at;
  reader.advance();
  reader.skip_spaces();
  let mut name = reader.name()?.text;
  reader.skip_spaces();
  if reader.skip(b'.') {
    reader.skip_spaces();
    let part = reader.name()?;
    if name == b"catalogs" && !is_word(&part.text) {
      return reader.wrong(part.span, "The name of a catalog has lowercase letters, digits, - and _");
    }
    if name == b"native" && !is_word(&part.text) {
      return reader.wrong(part.span, "The name of a library has lowercase letters, digits, - and _");
    }
    name.push(b'.');
    name.extend_from_slice(&part.text);
    reader.skip_spaces();
  }
  reader.expect(b']', "Expected ']'")?;
  let span = reader.since(start);
  reader.end_line()?;
  let known: [&[u8]; 7] =
    [b"package", b"build", b"native", b"workspace", b"catalog", b"dependencies", b"aliases"];
  let has_name = name.starts_with(b"catalogs.") || name.starts_with(b"native.");
  if !has_name && !known.contains(&name.as_slice()) {
    let message = "The tables are package, build, native, native.<name>, workspace, catalog, catalogs.<name>, dependencies and aliases";
    return reader.wrong(span, message);
  }
  if manifest.header(&name).is_some() {
    return reader.wrong(span, "This table is repeated");
  }
  manifest.headers.push(Header { table: name.clone(), span });
  Ok(name)
}

fn read_value(reader: &mut Reader) -> Result<Value> {
  if !reader.skip(b'[') {
    return reader.text().map(Value::Text);
  }
  let mut values = Vec::new();
  loop {
    reader.skip_lines();
    if reader.skip(b']') {
      return Ok(Value::List(values));
    }
    values.push(reader.text()?);
    reader.skip_lines();
    if !reader.skip(b',') && reader.peek() != Some(b']') {
      return reader.wrong(reader.at, "Expected ',' or ']'");
    }
  }
}

fn read_entry(reader: &mut Reader, manifest: &mut Manifest, table: &[u8]) -> Result<()> {
  let key = reader.name()?;
  reader.skip_spaces();
  reader.expect(b'=', "Expected '='")?;
  reader.skip_spaces();
  let value = read_value(reader)?;
  reader.end_line()?;
  if key.text.is_empty() {
    return reader.wrong(key.span, "Expected a name");
  }
  if manifest.find(table, &key.text).is_some() {
    return reader.wrong(key.span, "This name is repeated");
  }
  let entry = Entry { table: table.to_vec(), key, value };
  if let Some(name) = checks::check(reader, &entry)? {
    manifest.name = Some(name);
  }
  manifest.entries.push(entry);
  Ok(())
}

#[cfg(test)]
mod tests {
  use std::path::{Path, PathBuf};

  use super::parse;

  fn error(text: &str) -> String {
    match parse(Path::new("/p"), PathBuf::from("peak.toml"), text.as_bytes()) {
      Ok(_) => String::new(),
      Err(error) => error.to_string(),
    }
  }

  #[test]
  fn errors() {
    assert_eq!(error("[package]\nname = \"a\"\n"), "");
    assert_eq!(
      error("[package]\nname = \"a\n"),
      "peak.toml:2:8: error[C335]: This text has no closing quote"
    );
    assert_eq!(error("[package]\n[package]\n"), "peak.toml:2:1: error[C335]: This table is repeated");
    assert_eq!(error("\"\" = \"x\""), "peak.toml:1:1: error[C335]: Expected a name");
    assert_eq!(error("[package]\n"), "peak.toml:1:1: error[C335]: [package] needs a name");
  }

  #[test]
  fn any_bytes_are_an_error_or_a_manifest() {
    let pieces = b"[]=\"'\\#. \n\ra@\0,\xff";
    for length in 0..3000_usize {
      let at = |i| pieces[(i * 7 + length / (i + 1)) % pieces.len()];
      let text: Vec<u8> = (0..length % 60).map(at).collect();
      let _ = parse(Path::new("/p"), PathBuf::from("peak.toml"), &text);
    }
  }
}
