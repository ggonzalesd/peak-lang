//! SHA-256 of a byte stream, for the checksums in peak.lock.

const CONSTANTS: [u32; 64] = [
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98,
  0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
  0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8,
  0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
  0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
  0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
  0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
  0xc67178f2,
];

/// A hash in progress. Create it with `new`, add bytes with `update` and get
/// the digest with `finish`.
#[derive(Clone, Debug)]
pub struct Sha256 {
  state: [u32; 8],
  /// Number of bytes added so far.
  length: u64,
  block: [u8; 64],
}

impl Default for Sha256 {
  fn default() -> Self {
    Self::new()
  }
}

impl Sha256 {
  pub fn new() -> Self {
    Self {
      state: [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19],
      length: 0,
      block: [0; 64],
    }
  }

  /// Adds bytes to the hash.
  pub fn update(&mut self, mut data: &[u8]) {
    while !data.is_empty() {
      let used = (self.length % 64) as usize;
      let count = (64 - used).min(data.len());
      self.block[used..used + count].copy_from_slice(&data[..count]);
      self.length = self.length.wrapping_add(count as u64);
      data = &data[count..];
      if self.length.is_multiple_of(64) {
        self.mix();
      }
    }
  }

  /// Pads the message and returns the 32 bytes of the digest.
  pub fn finish(mut self) -> [u8; 32] {
    // The length is taken before the padding is added.
    let bits = self.length.wrapping_mul(8);
    self.update(&[0x80]);
    while self.length % 64 != 56 {
      self.update(&[0]);
    }
    self.update(&bits.to_be_bytes());
    let mut digest = [0u8; 32];
    for (chunk, word) in digest.as_chunks_mut::<4>().0.iter_mut().zip(self.state) {
      chunk.copy_from_slice(&word.to_be_bytes());
    }
    digest
  }

  /// Compresses the block in `self.block` into the state.
  fn mix(&mut self) {
    let mut words = [0u32; 64];
    for (word, bytes) in words.iter_mut().zip(self.block.as_chunks::<4>().0) {
      *word = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    }
    for index in 16..64 {
      let a = words[index - 15];
      let b = words[index - 2];
      let small_a = a.rotate_right(7) ^ a.rotate_right(18) ^ (a >> 3);
      let small_b = b.rotate_right(17) ^ b.rotate_right(19) ^ (b >> 10);
      words[index] =
        words[index - 16].wrapping_add(words[index - 7]).wrapping_add(small_a).wrapping_add(small_b);
    }
    let mut s = self.state;
    for index in 0..64 {
      let e = s[4];
      let big_e = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
      let choose = (e & s[5]) ^ (!e & s[6]);
      let first = s[7]
        .wrapping_add(big_e)
        .wrapping_add(choose)
        .wrapping_add(CONSTANTS[index])
        .wrapping_add(words[index]);
      let a = s[0];
      let big_a = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
      let majority = (a & s[1]) ^ (a & s[2]) ^ (s[1] & s[2]);
      let second = big_a.wrapping_add(majority);
      // Shift the working variables down by one.
      s = [first.wrapping_add(second), s[0], s[1], s[2], s[3].wrapping_add(first), s[4], s[5], s[6]];
    }
    for (state, value) in self.state.iter_mut().zip(s) {
      *state = state.wrapping_add(value);
    }
  }
}

/// Writes a digest as 64 lowercase hexadecimal digits.
pub fn hex(digest: &[u8; 32]) -> String {
  digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
  use super::*;

  fn hash(data: &[u8]) -> String {
    let mut sha = Sha256::new();
    sha.update(data);
    hex(&sha.finish())
  }

  #[test]
  fn empty_message() {
    assert_eq!(hash(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
  }

  #[test]
  fn abc() {
    assert_eq!(hash(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
  }

  #[test]
  fn message_of_448_bits() {
    let message = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
    assert_eq!(hash(message), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
  }

  #[test]
  fn one_million_a() {
    let data = vec![b'a'; 1_000_000];
    assert_eq!(hash(&data), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
  }

  #[test]
  fn split_updates_match_one_update() {
    let data: Vec<u8> = (0..300).map(|index| (index * 7) as u8).collect();
    let mut sha = Sha256::new();
    for piece in data.chunks(13) {
      sha.update(piece);
    }
    assert_eq!(hex(&sha.finish()), hash(&data));
  }

  #[test]
  fn hex_has_64_digits() {
    let text = hex(&[0xAB; 32]);
    assert_eq!(text.len(), 64);
    assert!(text.starts_with("abab"));
  }
}
