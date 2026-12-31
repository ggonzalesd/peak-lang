//! The positions table: the file paths, then each mark as the change from the
//! one before it.

use peak_source::Result;

use crate::writer::{Mark, check_program_size, invalid, push_number};

pub(crate) fn encode(files: &[String], marks: &[Mark]) -> Result<Vec<u8>> {
  let mut out = Vec::new();
  push_number(&mut out, files.len() as u64);
  for path in files {
    push_number(&mut out, path.len() as u64);
    out.extend_from_slice(path.as_bytes());
  }
  let mut previous = 0;
  for mark in marks {
    let delta = mark.offset.checked_sub(previous).ok_or_else(|| invalid("Marks are not in order"))?;
    push_number(&mut out, delta as u64);
    push_number(&mut out, u64::from(mark.span.file));
    push_number(&mut out, u64::from(mark.span.line));
    push_number(&mut out, u64::from(mark.span.column));
    previous = mark.offset;
  }
  check_program_size(out.len())?;
  Ok(out)
}
