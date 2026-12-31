//! The bytes of a .peakc file and the source positions at its end.

use super::{Program, SourcePosition};

const MAGIC: &[u8; 3] = b"PEK";
const VERSION: u8 = b'1';
/// The positions go last, followed by their length and this mark.
const MARK: &[u8; 4] = b"PEKP";
const FOOTER: usize = MARK.len() + 4;

impl Program {
  /// Reads the bytes of a file. Only the verifier checks the code.
  pub fn load(bytes: &[u8]) -> Result<Self, &'static str> {
    let Some((header, mut code)) = bytes.split_first_chunk::<4>() else {
      return Err("Invalid bytecode header");
    };
    let [magic @ .., version] = header;
    if magic != MAGIC {
      return Err("Invalid bytecode header");
    }
    if *version != VERSION {
      return Err("Unsupported bytecode version, compile the source again");
    }
    let mut positions = None;
    if let Some((rest, footer)) = code.split_last_chunk::<FOOTER>() {
      let [a, b, c, d, mark @ ..] = *footer;
      if mark == *MARK {
        let size = usize::try_from(u32::from_le_bytes([a, b, c, d])).ok();
        let split = size.and_then(|size| rest.len().checked_sub(size));
        let split = split.and_then(|at| rest.split_at_checked(at));
        let (body, table) = split.ok_or("Invalid position table")?;
        code = body;
        positions = Some(table.to_vec());
      }
    }
    Ok(Self { code: code.to_vec(), positions, tests: Vec::new() })
  }

  /// The bytes of the file. The tests are not stored.
  pub fn save(&self) -> Vec<u8> {
    let mut bytes = Vec::from(MAGIC);
    bytes.push(VERSION);
    bytes.extend_from_slice(&self.code);
    if let Some(positions) = &self.positions {
      bytes.extend_from_slice(positions);
      // A table of 4 GiB cannot be produced.
      bytes.extend_from_slice(&u32::try_from(positions.len()).unwrap_or(u32::MAX).to_le_bytes());
      bytes.extend_from_slice(MARK);
    }
    bytes
  }

  /// Returns `None` if the program does not store the position of the
  /// instruction at this offset of the code.
  pub fn find_position(&self, offset: usize) -> Option<SourcePosition<'_>> {
    let table = Table(self.positions.as_deref()?);
    let mut at = 0;
    let files = table.number(&mut at)?;
    let first = at;
    for _ in 0..files {
      table.path(&mut at)?;
    }
    // The last entry at or before the offset belongs to the instruction.
    let mut start = 0u64;
    let mut found = None;
    while at < table.0.len() {
      let delta = table.number(&mut at)?;
      let file = table.number(&mut at)?;
      let line = table.number(&mut at)?;
      let column = table.number(&mut at)?;
      if file >= files {
        return None;
      }
      start = start.checked_add(u64::from(delta))?;
      if u64::try_from(offset).is_ok_and(|offset| start > offset) {
        break;
      }
      found = Some((file, line, column));
    }
    let (file, line, column) = found?;
    let mut at = first;
    for _ in 0..file {
      table.path(&mut at)?;
    }
    Some(SourcePosition { path: table.path(&mut at)?, line, column })
  }
}

/// The position table, where every read is checked.
struct Table<'a>(&'a [u8]);

impl<'a> Table<'a> {
  fn number(&self, at: &mut usize) -> Option<u32> {
    let mut value = 0u32;
    for shift in (0..32).step_by(7) {
      let byte = *self.0.get(*at)?;
      *at += 1;
      // The bits above the value are lost.
      value |= u32::from(byte & 127) << shift;
      if byte < 128 {
        return Some(value);
      }
    }
    None
  }

  fn path(&self, at: &mut usize) -> Option<&'a [u8]> {
    let length = usize::try_from(self.number(at)?).ok()?;
    let path = self.0.get(*at..at.checked_add(length)?)?;
    *at += length;
    Some(path)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn save_returns_the_loaded_bytes() {
    for bytes in [&b"PEK1\0\0\0"[..], b"PEK1abc\x01z\x02\0\0\0PEKP", b"PEK1\0\0\0\0PEKP"] {
      let program = Program::load(bytes);
      assert_eq!(program.map(|program| program.save()), Ok(bytes.to_vec()));
    }
    assert_eq!(Program::load(b"PEK").err(), Some("Invalid bytecode header"));
    assert_eq!(Program::load(b"PEK1\x02\xff\0\0\0PEKP").err(), Some("Invalid position table"));
  }

  #[test]
  fn positions_of_instructions() {
    // One file, then entries for offsets 2 and 5.
    let table = vec![1, 1, b'a', 2, 0, 1, 3, 3, 0, 2, 7];
    let program = Program { positions: Some(table.clone()), ..Program::default() };
    assert_eq!(program.find_position(1), None);
    let at = |offset| program.find_position(offset).map(|found| (found.path, found.line, found.column));
    assert_eq!(at(2), Some((&b"a"[..], 1, 3)));
    assert_eq!(at(9), Some((&b"a"[..], 2, 7)));
    for length in 0..table.len() {
      let cut = Program { positions: table.get(..length).map(<[u8]>::to_vec), ..Program::default() };
      let _ = cut.find_position(9);
    }
  }
}
