//! The names that editors give to files, such as `file:///home/ana/a%20b.peak`.

/// The path of a file. None for a text that is not in a file.
pub(crate) fn to_path(uri: &str) -> Option<String> {
  let rest = uri.strip_prefix("file://")?;
  // What goes before the path is the name of the computer.
  let path = &rest[rest.find('/')?..];
  let mut bytes = Vec::with_capacity(path.len());
  let mut left = path.as_bytes();
  while let Some((&first, rest)) = left.split_first() {
    let code = rest.get(..2).filter(|_| first == b'%').and_then(|code| std::str::from_utf8(code).ok());
    if let Some(byte) = code.and_then(|code| u8::from_str_radix(code, 16).ok()) {
      bytes.push(byte);
      left = &rest[2..];
    } else {
      bytes.push(first);
      left = rest;
    }
  }
  String::from_utf8(bytes).ok()
}

pub(crate) fn from_path(path: &str) -> String {
  let mut uri = String::from("file://");
  for byte in path.bytes() {
    if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
      uri.push(char::from(byte));
    } else {
      uri.push_str(&format!("%{byte:02X}"));
    }
  }
  uri
}

#[cfg(test)]
mod tests {
  use super::{from_path, to_path};

  #[test]
  fn paths() {
    for path in ["/a/b.peak", "/año 1/100%.peak", "/a%20b", "/@x/[y]+?#.peak"] {
      assert_eq!(to_path(&from_path(path)).as_deref(), Some(path));
    }
    assert_eq!(from_path("/a b/ñ"), "file:///a%20b/%C3%B1");
    assert_eq!(to_path("file://computer/a").as_deref(), Some("/a"));
    assert_eq!(to_path("file:///a%2").as_deref(), Some("/a%2"));
    assert_eq!(to_path("untitled:Untitled-1"), None);
    assert_eq!(to_path("file:///%FF"), None);
  }
}
