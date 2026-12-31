//! Errors with the same limits of length as the ones of the C compiler.

use std::path::Path;

use peak_source::{Diagnostic, Span, clip};

/// The longest message and path that an error keeps.
const MESSAGE: usize = 255;
const PATH: usize = 4095;

/// Bytes of a file or of a name as text, cut to a length.
pub(crate) fn cut(bytes: impl AsRef<[u8]>, length: usize) -> String {
  clip(&String::from_utf8_lossy(bytes.as_ref()), length).to_owned()
}

pub(crate) fn name_of(path: &Path) -> String {
  path.to_string_lossy().into_owned()
}

pub(crate) fn error(
  path: impl AsRef<str>,
  span: Span,
  code: &'static str,
  message: impl AsRef<str>,
) -> Box<Diagnostic> {
  Diagnostic::new(span, code, clip(message.as_ref(), MESSAGE)).in_file(clip(path.as_ref(), PATH))
}

/// An error without a position.
pub(crate) fn plain(path: impl AsRef<str>, code: &'static str, message: impl AsRef<str>) -> Box<Diagnostic> {
  error(path, Span::default(), code, message)
}

/// The folder of a package disappeared after it was checked.
pub(crate) fn unexplained() -> Box<Diagnostic> {
  plain("peak", "C334", "Cannot read the folder of a package")
}
