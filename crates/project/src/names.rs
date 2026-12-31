//! What a name, a version and the source of a dependency can be.

use std::cmp::Ordering;

fn is_word_byte(c: u8) -> bool {
  c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_'
}

pub(crate) fn is_word(text: &[u8]) -> bool {
  text.first().is_some_and(u8::is_ascii_lowercase) && text.iter().all(|&c| is_word_byte(c))
}

pub(crate) fn is_package_name(text: &[u8]) -> bool {
  let text = text.strip_prefix(b"extra/").unwrap_or(text);
  is_word(text) && text != b"std" && text != b"extra"
}

/// The digits at the start and the rest.
fn number(text: &[u8]) -> (&[u8], &[u8]) {
  let end = text.iter().position(|c| !c.is_ascii_digit()).unwrap_or(text.len());
  text.split_at_checked(end).unwrap_or((text, b""))
}

/// Three numbers, and maybe a suffix as in 1.0.0-beta.1
pub(crate) fn is_version(mut text: &[u8]) -> bool {
  for part in 0..3 {
    let (digits, rest) = number(text);
    if digits.is_empty() || (digits.len() > 1 && text.first() == Some(&b'0')) {
      return false;
    }
    text = rest;
    if part < 2 {
      let Some(rest) = text.strip_prefix(b".") else { return false };
      text = rest;
    }
  }
  match text.split_first() {
    None => true,
    Some((b'-', suffix)) => {
      !suffix.is_empty() && suffix.iter().all(|&c| c.is_ascii_alphanumeric() || c == b'-' || c == b'.')
    }
    Some(_) => false,
  }
}

/// The user, the name and maybe the version, as in ana/router@3.4.0
pub(crate) fn is_github(mut text: &[u8], versioned: bool) -> bool {
  for part in 0..2 {
    // A name such as .. would leave the folder of the cache.
    if !text.first().is_some_and(|&c| c.is_ascii_alphanumeric() || c == b'_') {
      return false;
    }
    let end = text.iter().position(|&c| !(c.is_ascii_alphanumeric() || b"-_.".contains(&c)));
    text = end.and_then(|end| text.get(end..)).unwrap_or_default();
    if part == 0 {
      let Some(rest) = text.strip_prefix(b"/") else { return false };
      text = rest;
    }
  }
  if versioned { text.strip_prefix(b"@").is_some_and(is_version) } else { text.is_empty() }
}

pub(crate) fn has_parent(path: &[u8]) -> bool {
  path.split(|&c| c == b'/').any(|part| part == b"..")
}

/// Where a dependency comes from. Each one has the text after the colon.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Spec<'a> {
  Github(&'a [u8]),
  Path(&'a [u8]),
  /// Empty for the member with the name of the dependency.
  Workspace(&'a [u8]),
  /// Empty for the primary catalog.
  Catalog(&'a [u8]),
}

impl<'a> Spec<'a> {
  pub(crate) fn of(text: &'a [u8]) -> Option<Self> {
    let after = |start: &str| text.strip_prefix(start.as_bytes());
    after("github:")
      .map(Spec::Github)
      .or_else(|| after("path:").map(Spec::Path))
      .or_else(|| after("workspace:").map(Spec::Workspace))
      .or_else(|| after("catalog:").map(Spec::Catalog))
  }
}

/// Why a source such as "workspace:" is not valid. A catalog has fewer kinds.
pub(crate) fn source_problem(text: &[u8], catalog: bool) -> Option<&'static str> {
  match Spec::of(text) {
    Some(Spec::Github(place)) => {
      (!is_github(place, true)).then_some("Expected a version, as in \"github:ana/router@3.4.0\"")
    }
    Some(Spec::Path(folder)) => (folder.first().is_none_or(|&c| c == b'/'))
      .then_some("Expected a relative folder, as in \"path:../shared\""),
    _ if catalog => Some("Expected \"github:user/name@version\" or \"path:folder\""),
    Some(Spec::Workspace(name)) => (!name.is_empty() && !is_package_name(name))
      .then_some("Expected the name of a member, as in \"workspace:users\""),
    Some(Spec::Catalog(name)) => {
      (!name.is_empty() && !is_word(name)).then_some("Expected the name of a catalog, as in \"catalog:old\"")
    }
    None => Some("Expected \"workspace:\", \"catalog:\", \"github:user/name@version\" or \"path:folder\""),
  }
}

/// Compares two numbers without a size limit. Both have no zeros before them.
fn compare(a: &[u8], b: &[u8]) -> Ordering {
  a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// A release is newer than its versions with a suffix.
pub(crate) fn is_newer(mut version: &[u8], mut old: &[u8]) -> bool {
  for part in 0..3 {
    let (new_number, new_rest) = number(version);
    let (old_number, old_rest) = number(old);
    match compare(new_number, old_number) {
      Ordering::Equal => {}
      order => return order == Ordering::Greater,
    }
    let skip = usize::from(part < 2);
    version = new_rest.get(skip..).unwrap_or_default();
    old = old_rest.get(skip..).unwrap_or_default();
  }
  version.is_empty() && !old.is_empty()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn versions() {
    assert!(is_version(b"1.0.0") && is_version(b"0.10.2-beta.1"));
    assert!(!is_version(b"1.0") && !is_version(b"01.0.0") && !is_version(b"1.0.0-"));
    assert!(is_newer(b"1.10.0", b"1.9.0") && is_newer(b"1.0.0", b"1.0.0-beta"));
    assert!(!is_newer(b"1.0.0", b"1.0.0") && !is_newer(b"1.0.0", b"2.0.0"));
  }

  #[test]
  fn sources() {
    assert!(is_github(b"ana/router@3.4.0", true) && is_github(b"ana/router", false));
    assert!(!is_github(b"../router@3.4.0", true) && !is_github(b"ana/..@1.0.0", true));
    assert!(source_problem(b"path:/abs", false).is_some());
    assert!(source_problem(b"workspace:", false).is_none());
    assert!(source_problem(b"workspace:", true).is_some());
    assert!(is_package_name(b"extra/a") && !is_package_name(b"std") && !is_package_name(b"Ana"));
  }
}
