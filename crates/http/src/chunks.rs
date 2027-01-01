//! Bodies that arrive in chunks, each one with its size before it.

use crate::Invalid;

/// A size with its extensions.
const LONGEST_LINE: usize = 1024;

/// The next line without its end, and where the next one starts.
fn line(bytes: &[u8], from: usize) -> Result<Option<(&[u8], usize)>, Invalid> {
  let rest = bytes.get(from..).unwrap_or_default();
  match rest.iter().take(LONGEST_LINE).position(|&byte| byte == b'\n') {
    Some(end) => {
      let line = rest.get(..end).and_then(|line| line.strip_suffix(b"\r"));
      let line = line.ok_or_else(|| Invalid::bad("A chunk does not end with \\r\\n"))?;
      Ok(Some((line, from + end + 1)))
    }
    None if rest.len() >= LONGEST_LINE => Err(Invalid::bad("The line of a chunk is too long")),
    None => Ok(None),
  }
}

fn size(line: &[u8]) -> Result<usize, Invalid> {
  let invalid = || Invalid::bad("The size of a chunk is not valid");
  let digits = line.split(|&byte| byte == b';').next().unwrap_or_default().trim_ascii_end();
  // More digits would not fit in a number.
  if digits.is_empty() || digits.len() > 12 || !digits.iter().all(u8::is_ascii_hexdigit) {
    return Err(invalid());
  }
  let text = std::str::from_utf8(digits).map_err(|_| invalid())?;
  usize::from_str_radix(text, 16).map_err(|_| invalid())
}

/// Calls `found` with each chunk. Gives where the body ends, if it arrived.
fn walk<'b>(bytes: &'b [u8], mut found: impl FnMut(&'b [u8])) -> Result<Option<usize>, Invalid> {
  let mut at = 0;
  loop {
    let Some((text, next)) = line(bytes, at)? else { return Ok(None) };
    let size = size(text)?;
    at = next;
    if size == 0 {
      break;
    }
    let Some(chunk) = bytes.get(at..at + size) else { return Ok(None) };
    match bytes.get(at + size..at + size + 2) {
      Some(b"\r\n") => {}
      Some(_) => return Err(Invalid::bad("A chunk does not have its size")),
      None => return Ok(None),
    }
    found(chunk);
    at += size + 2;
  }
  // The headers after the body, which nobody reads.
  loop {
    let Some((text, next)) = line(bytes, at)? else { return Ok(None) };
    at = next;
    if text.is_empty() {
      return Ok(Some(at));
    }
  }
}

/// How many bytes the body has with its sizes, once all of it arrived. One that
/// is not valid ends where it is, and `join_chunks` says why.
pub fn chunked_end(bytes: &[u8]) -> Option<usize> {
  walk(bytes, |_| {}).unwrap_or(Some(bytes.len()))
}

/// The body without its sizes.
pub fn join_chunks(bytes: &[u8]) -> Result<Vec<u8>, Invalid> {
  let mut body = Vec::with_capacity(bytes.len());
  let end = walk(bytes, |chunk| body.extend_from_slice(chunk))?;
  end.map(|_| body).ok_or_else(|| Invalid::bad("The body is not complete"))
}

/// A part of a body. Without bytes it is the last one.
pub fn chunk(bytes: &[u8]) -> Vec<u8> {
  let mut result = format!("{:x}\r\n", bytes.len()).into_bytes();
  result.extend_from_slice(bytes);
  result.extend_from_slice(b"\r\n");
  result
}
