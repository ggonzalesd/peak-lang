//! Lines of a file or of what a process writes, as soon as they are complete.

use std::io::{ErrorKind, Read};

use crate::{Failure, text};

const CHUNK: usize = 1 << 16;

/// The next lines without their breaks, or none at the end. It keeps in `rest`
/// what it read after the last one.
pub fn next_lines(source: &mut impl Read, rest: &mut Vec<u8>) -> Result<Vec<String>, Failure> {
  let mut chunk = vec![0; CHUNK];
  let mut searched = 0;
  loop {
    let found = rest.get(searched..).unwrap_or_default().iter().rposition(|&byte| byte == b'\n');
    if let Some(last) = found {
      let after = rest.split_off(searched + last + 1);
      let mut whole = text(std::mem::replace(rest, after))?;
      whole.pop();
      return Ok(whole.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line).to_owned()).collect());
    }
    searched = rest.len();
    let count = match source.read(&mut chunk) {
      Ok(count) => count,
      Err(error) if error.kind() == ErrorKind::Interrupted => continue,
      Err(error) => return Err(error.into()),
    };
    if count == 0 {
      let last = text(std::mem::take(rest))?;
      return Ok(if last.is_empty() { Vec::new() } else { vec![last] });
    }
    rest.extend_from_slice(chunk.get(..count).unwrap_or_default());
  }
}
