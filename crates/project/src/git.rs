//! Runs git, without a shell, to see the versions of a package and to download
//! one to the cache.

use std::fs::{self, DirBuilder};
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::Project;
use crate::lock::Locked;
use crate::manifest::read_manifest;
use crate::names::{is_newer, is_version};
use crate::paths;
use crate::report::{cut, name_of};
use crate::store::{hash_folder, location, remove_folder};

/// Why git failed. None if it ran and failed, after writing its own message.
type Failure = Option<String>;

const NO_GIT: &str = "Cannot run git. Install it to use packages from GitHub";

/// Returns what git writes.
fn git(arguments: &[&[u8]]) -> Result<Vec<u8>, Failure> {
  let mut command = Command::new("git");
  command.args(arguments.iter().map(|argument| paths::from_bytes(argument.to_vec())));
  // The variables of a hook of git name another repository.
  command.env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE");
  // A repository that does not exist would ask for a password.
  command.env("GIT_TERMINAL_PROMPT", "0");
  command.stdin(Stdio::inherit()).stdout(Stdio::piped()).stderr(Stdio::inherit());
  let output = command.output().map_err(|error| {
    let missing = matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied);
    Some(if missing { NO_GIT } else { "Cannot start git" }.to_owned())
  })?;
  match output.status.code() {
    Some(0) => Ok(output.stdout),
    Some(127) => Err(Some(NO_GIT.to_owned())),
    _ => Err(None),
  }
}

fn address(source: &str) -> String {
  let place = location(source).split('@').next().unwrap_or_default();
  format!("https://github.com/{place}.git")
}

fn version_of(source: &str) -> &str {
  source.split_once('@').map_or("", |(_, version)| version)
}

/// Leaves the files of the tag in the folder and returns its commit.
fn checkout(folder: &Path, source: &str) -> Result<String, Failure> {
  let at = paths::bytes(folder);
  let version = version_of(source);
  let tag = format!("refs/tags/v{version}");
  let url = address(source);
  git(&[b"init", b"--quiet", b"--template=", at])?;
  // The same bytes in every computer, whatever the settings of git are.
  let info = paths::join(folder, b".git/info");
  let _ = fs::create_dir(&info);
  let attributes = "* -text !eol -filter -ident !working-tree-encoding\n";
  if fs::write(paths::join(&info, b"attributes"), attributes).is_err() {
    return Err(Some("Cannot write in the cache".to_owned()));
  }
  let fetch: [&[u8]; 10] = [
    b"-C",
    at,
    b"fetch",
    b"--quiet",
    b"--depth",
    b"1",
    b"--no-tags",
    b"--no-recurse-submodules",
    url.as_bytes(),
    tag.as_bytes(),
  ];
  git(&fetch)
    .map_err(|reason| reason.or_else(|| Some(format!("Cannot download the tag v{version} of {url}"))))?;
  let files: [&[u8]; 10] = [
    b"-C",
    at,
    b"-c",
    b"core.symlinks=true",
    b"-c",
    b"core.hooksPath=/dev/null",
    b"checkout",
    b"--quiet",
    b"--detach",
    b"FETCH_HEAD",
  ];
  let text = git(&files)
    .and_then(|_| git(&[b"-C", at, b"rev-parse", b"HEAD"]))
    .map_err(|reason| reason.or_else(|| Some("git cannot write the files of the package".to_owned())))?;
  if !remove_folder(&paths::join(folder, b".git")) {
    return Err(Some("Cannot write in the cache".to_owned()));
  }
  let commit = text.split(|&c| c == b'\n').next().unwrap_or_default();
  Ok(String::from_utf8_lossy(commit).into_owned())
}

fn check_package(folder: &Path, source: &str) -> Result<(), String> {
  if !paths::exists(folder, "peak.toml") {
    return Err("The package has no peak.toml".to_owned());
  }
  let manifest = read_manifest(folder, paths::join(folder, b"peak.toml"))
    .map_err(|error| format!("Its peak.toml has an error in line {}: {}", error.span.line, error.message))?;
  if manifest.name.is_none() {
    return Err("Its peak.toml has no [package]".to_owned());
  }
  let version = manifest.find_text(b"package", b"version").map(|word| word.text.as_slice());
  let wanted = version_of(source);
  if version != Some(wanted.as_bytes()) {
    let found = version.map_or_else(|| "nothing".into(), String::from_utf8_lossy);
    return Err(format!("Its peak.toml says version {found} and not {wanted}"));
  }
  Ok(())
}

/// A new folder that only the user can see.
fn temporary_folder(base: &Path) -> Option<PathBuf> {
  for _ in 0..100 {
    let random = RandomState::new().hash_one(0);
    let path = paths::join(base, format!("download.{:06x}", random & 0xff_ffff).as_bytes());
    match DirBuilder::new().mode(0o700).create(&path) {
      Ok(()) => return Some(path),
      Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
      Err(_) => return None,
    }
  }
  None
}

impl Project {
  /// Downloads the tag of a source to the cache. Fails with a reason, also if a
  /// locked package is not the same.
  pub(crate) fn download(
    &self,
    source: &str,
    expected: Option<&Locked>,
  ) -> Result<(Locked, PathBuf), String> {
    let Some(base) = &self.cache else {
      return Err("Set HOME or XDG_CACHE_HOME to store the packages".into());
    };
    if !paths::create_folders(base) {
      return Err(format!("Cannot create the cache {}", name_of(base)));
    }
    let temporary = temporary_folder(base).ok_or("Cannot write in the cache")?;
    let result = self.fill(&temporary, source, expected);
    if temporary.try_exists().unwrap_or(false) {
      remove_folder(&temporary);
    }
    result
  }

  fn fill(
    &self,
    temporary: &Path,
    source: &str,
    expected: Option<&Locked>,
  ) -> Result<(Locked, PathBuf), String> {
    let commit = checkout(temporary, source)
      .map_err(|reason| reason.unwrap_or_else(|| "git cannot create a repository in the cache".into()))?;
    if let Some(expected) = expected
      && expected.commit != commit
    {
      let (before, now) = (cut(&expected.commit, 12), cut(&commit, 12));
      return Err(format!("Its tag changed after peak.lock: it was the commit {before} and now it is {now}"));
    }
    check_package(temporary, source)?;
    let sha = hash_folder(temporary)?;
    if expected.is_some_and(|expected| expected.sha != sha) {
      return Err("Its content does not have the sha256 of peak.lock".into());
    }
    let folder = self.cached_folder(source, &sha).ok_or("Cannot write in the cache")?;
    // Another process can finish the same package before.
    let created = paths::parent(&folder).is_some_and(|above| paths::create_folders(&above));
    if !created || (fs::rename(temporary, &folder).is_err() && !paths::exists(&folder, "peak.toml")) {
      return Err("Cannot write in the cache".into());
    }
    Ok((Locked { source: source.to_owned(), commit, sha }, folder))
  }
}

/// The highest version among the tags, without the ones like 2.0.0-beta. Takes
/// a source with or without a version.
pub(crate) fn latest_version(source: &str) -> Result<String, String> {
  let url = address(source);
  let text = git(&[b"ls-remote", b"--tags", b"--refs", url.as_bytes()])
    .map_err(|reason| reason.unwrap_or_else(|| format!("Cannot read the versions of {url}")))?;
  highest(&text).ok_or_else(|| format!("{url} has no version, which is a tag such as v1.0.0"))
}

/// Reads the lines of git ls-remote.
fn highest(text: &[u8]) -> Option<String> {
  let mut best: Option<&[u8]> = None;
  for line in text.split(|&c| c == b'\n') {
    let Some(tab) = line.iter().position(|&c| c == b'\t') else { continue };
    let Some(version) = line.get(tab..).and_then(|rest| rest.strip_prefix(b"\trefs/tags/v")) else {
      continue;
    };
    if is_version(version) && !version.contains(&b'-') && best.is_none_or(|best| is_newer(version, best)) {
      best = Some(version);
    }
  }
  best.map(|version| String::from_utf8_lossy(version).into_owned())
}

#[cfg(test)]
mod tests {
  use super::{address, highest};

  #[test]
  fn tags() {
    let text = b"a\trefs/tags/v1.9.0\nb\trefs/tags/v1.10.0\nc\trefs/tags/v2.0.0-beta\nd\trefs/tags/vnext\n";
    assert_eq!(highest(text).as_deref(), Some("1.10.0"));
    assert_eq!(highest(b""), None);
    assert_eq!(address("github:a/b@1.0.0"), "https://github.com/a/b.git");
  }
}
