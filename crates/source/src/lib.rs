//! Positions in the source, errors of the compiler and how it opens files.

use std::fmt;

/// Lines and byte columns start at one. Offsets and lengths count bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
  pub line: u32,
  pub column: u32,
  pub offset: u32,
  pub length: u32,
  /// Index of the file in the order in which the compiler found them.
  pub file: u32,
}

/// An error for the user. The line is zero if it has no position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
  pub code: &'static str,
  pub message: String,
  /// As shown to the user. Empty until someone knows the file of the span.
  pub path: String,
  pub span: Span,
}

/// Boxed because results are returned everywhere and errors are rare.
pub type Result<T> = std::result::Result<T, Box<Diagnostic>>;

impl Diagnostic {
  pub fn new(span: Span, code: &'static str, message: impl Into<String>) -> Box<Self> {
    Box::new(Self { code, message: message.into(), path: String::new(), span })
  }

  /// The program can run with it.
  pub fn is_warning(&self) -> bool {
    self.code.starts_with('W')
  }

  pub fn in_file(mut self: Box<Self>, path: impl Into<String>) -> Box<Self> {
    self.path = path.into();
    self
  }
}

impl fmt::Display for Diagnostic {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let kind = if self.is_warning() { "warning" } else { "error" };
    write!(
      f,
      "{}:{}:{}: {kind}[{}]: {}",
      self.path, self.span.line, self.span.column, self.code, self.message
    )
  }
}

impl std::error::Error for Diagnostic {}

/// The start of a text, for messages. Counts bytes and never cuts a character.
pub fn clip(text: &str, bytes: usize) -> &str {
  &text[..text.floor_char_boundary(bytes)]
}

/// A file that the compiler reads.
#[derive(Clone, Debug, Default)]
pub struct Source {
  /// Shown in errors.
  pub path: String,
  /// Equal for two paths of the same file.
  pub identity: String,
  pub text: Vec<u8>,
  /// Keep the tests of the file. Only for the first one.
  pub tests: bool,
  /// The last statement can go without its `;`, as in `peak -e`. Only for the
  /// first file.
  pub open_end: bool,
}

#[derive(Debug)]
pub enum OpenError {
  /// The file does not exist. The compiler explains it.
  Missing,
  /// The file exists and reading it failed.
  Unreadable,
  /// Something else, such as a wrong peak.toml. An empty path means that the
  /// error is in the import itself.
  Explained(Box<Diagnostic>),
}

/// Finds what an import names: a path relative to the importing file, a package
/// such as "users" or an alias such as "@/config.peak".
pub trait Loader {
  fn open(&mut self, importer: &str, path: &str) -> std::result::Result<Source, OpenError>;

  /// The file of a library of C, from the name that a file of Peak writes.
  fn library(&mut self, _path: &str, name: &str) -> Result<String> {
    match is_library_file(name) {
      true => Ok(name.to_owned()),
      false => {
        let message = "Write the file of the library, as in extern \"libsqlite3.so.0\"";
        Err(Diagnostic::new(Span::default(), "C352", message))
      }
    }
  }

  /// What names the package of a file. Empty if it has none.
  fn package(&self, _path: &str) -> String {
    String::new()
  }
}

/// Whether this is the file of a library of the system, as `libm.so.6`. It has
/// no folder, so only the system chooses where to look.
pub fn is_library_file(name: &str) -> bool {
  let known = |c: u8| c.is_ascii_alphanumeric() || b"._+-".contains(&c);
  (name.ends_with(".so") || name.contains(".so.")) && name.bytes().all(known)
}

/// The system and the processor, as in `linux-x64`.
pub fn target() -> String {
  let processor = match std::env::consts::ARCH {
    "x86_64" => "x64",
    "aarch64" => "arm64",
    other => other,
  };
  format!("{}-{processor}", std::env::consts::OS)
}

/// Only the std modules can be imported.
pub struct NoFiles;

impl Loader for NoFiles {
  fn open(&mut self, _: &str, _: &str) -> std::result::Result<Source, OpenError> {
    Err(OpenError::Missing)
  }
}

#[cfg(test)]
mod tests {
  use super::clip;

  #[test]
  fn clip_keeps_whole_characters() {
    assert_eq!(clip("año", 2), "a");
    assert_eq!(clip("año", 3), "añ");
    assert_eq!(clip("a", 9), "a");
  }
}
