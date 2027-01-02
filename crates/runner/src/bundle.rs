//! An executable with a program at its end: the runner, the bytecode, a JSON
//! that says where each part is, the size of that JSON and a mark.

use std::io::{self, Read, Seek, SeekFrom, Write};

use peak_source::target;
use serde::{Deserialize, Serialize};

const MARK: &[u8; 8] = b"PEAKEXE1";
/// The size and the mark.
const FOOTER: usize = 8 + MARK.len();
/// A larger one is not from `peak build`.
const LARGEST_MANIFEST: u64 = 16 * 1024 * 1024;

/// Where the bytes of a part are, from the start of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
  pub at: u64,
  pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
  /// The version of Peak that made it.
  pub peak: String,
  /// The system and the processor, as in linux-x64.
  pub target: String,
  pub name: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub version: Option<String>,
  pub program: Part,
  /// The libraries of C that are not of the system.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub libraries: Vec<Library>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Library {
  /// What the bytecode calls it.
  pub name: String,
  pub file: Part,
}

/// What `read` finds.
#[derive(Debug)]
pub struct Bundle {
  pub manifest: Manifest,
  pub program: Vec<u8>,
  /// In the order of the manifest.
  pub libraries: Vec<Vec<u8>>,
}

#[derive(Debug)]
pub enum Problem {
  Io,
  Damaged,
}

impl Problem {
  pub fn message(&self) -> &'static str {
    match self {
      Self::Io => "Cannot read this executable",
      Self::Damaged => "The program in this executable is damaged",
    }
  }
}

impl From<io::Error> for Problem {
  fn from(_: io::Error) -> Self {
    Self::Io
  }
}

/// Writes the runner with a program.
pub fn write(
  out: &mut impl Write,
  runner: &[u8],
  program: &[u8],
  libraries: &[(String, Vec<u8>)],
  name: &str,
  version: Option<&str>,
) -> io::Result<()> {
  let mut at = (runner.len() + program.len()) as u64;
  let mut parts = Vec::with_capacity(libraries.len());
  for (name, bytes) in libraries {
    let size = bytes.len() as u64;
    parts.push(Library { name: name.clone(), file: Part { at, size } });
    at += size;
  }
  let manifest = Manifest {
    peak: env!("CARGO_PKG_VERSION").to_owned(),
    target: target(),
    name: name.to_owned(),
    version: version.map(str::to_owned),
    program: Part { at: runner.len() as u64, size: program.len() as u64 },
    libraries: parts,
  };
  let text = serde_json::to_vec(&manifest)?;
  out.write_all(runner)?;
  out.write_all(program)?;
  for (_, bytes) in libraries {
    out.write_all(bytes)?;
  }
  out.write_all(&text)?;
  out.write_all(&(text.len() as u64).to_le_bytes())?;
  out.write_all(MARK)
}

/// The program at the end of a file, or `None` if it has none.
pub fn read(file: &mut (impl Read + Seek)) -> Result<Option<Bundle>, Problem> {
  let end = file.seek(SeekFrom::End(0))?;
  let Some(footer) = end.checked_sub(FOOTER as u64) else { return Ok(None) };
  let mut bytes = [0; FOOTER];
  file.seek(SeekFrom::Start(footer))?;
  file.read_exact(&mut bytes)?;
  let Some((size, mark)) = bytes.split_first_chunk::<8>() else { return Err(Problem::Damaged) };
  if mark != MARK {
    return Ok(None);
  }
  let size = u64::from_le_bytes(*size);
  let start = footer.checked_sub(size).filter(|_| size <= LARGEST_MANIFEST).ok_or(Problem::Damaged)?;
  let text = part(file, Part { at: start, size }, footer)?;
  let manifest: Manifest = serde_json::from_slice(&text).map_err(|_| Problem::Damaged)?;
  let program = part(file, manifest.program, start)?;
  let mut libraries = Vec::with_capacity(manifest.libraries.len());
  for library in &manifest.libraries {
    libraries.push(part(file, library.file, start)?);
  }
  Ok(Some(Bundle { manifest, program, libraries }))
}

fn part(file: &mut (impl Read + Seek), part: Part, limit: u64) -> Result<Vec<u8>, Problem> {
  let inside = part.at.checked_add(part.size).is_some_and(|end| end <= limit);
  let size = usize::try_from(part.size).ok().filter(|_| inside).ok_or(Problem::Damaged)?;
  let mut bytes = vec![0; size];
  file.seek(SeekFrom::Start(part.at))?;
  file.read_exact(&mut bytes)?;
  Ok(bytes)
}

#[cfg(test)]
mod tests {
  use std::io::Cursor;

  use super::{Bundle, FOOTER, Problem, read, write};

  fn made() -> Vec<u8> {
    let mut out = Vec::new();
    write(&mut out, b"RUNNER", b"CODE", &[("./a.so".into(), b"ELF".to_vec())], "shop", Some("1.0.0"))
      .unwrap();
    out
  }

  #[test]
  fn comes_back() {
    let Bundle { manifest, program, libraries } = read(&mut Cursor::new(made())).unwrap().unwrap();
    assert_eq!(program, b"CODE");
    assert_eq!((manifest.libraries[0].name.as_str(), libraries), ("./a.so", vec![b"ELF".to_vec()]));
    assert_eq!((manifest.name.as_str(), manifest.version.as_deref()), ("shop", Some("1.0.0")));
    assert_eq!(manifest.program.at, 6);
  }

  #[test]
  fn without_a_program() {
    for text in [b"".as_slice(), b"RUNNER", b"a runner that is longer than the footer"] {
      assert!(matches!(read(&mut Cursor::new(text)), Ok(None)));
    }
  }

  #[test]
  fn any_changed_byte_is_an_error_or_a_program() {
    let bytes = made();
    for at in 0..bytes.len() {
      for value in [0, b'9', 0xff] {
        let mut changed = bytes.clone();
        changed[at] = value;
        let _ = read(&mut Cursor::new(changed));
      }
    }
    let mut large = bytes.clone();
    let size = large.len() - FOOTER;
    large[size..size + 8].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(matches!(read(&mut Cursor::new(large)), Err(Problem::Damaged)));
  }
}
