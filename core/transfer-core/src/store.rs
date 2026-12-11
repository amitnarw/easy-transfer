//! On-disk resume state: packed chunk bitmap + partial-file bookkeeping.
//!
//! The bitmap is persisted after accepted chunks (batched flush) so a
//! kill/reboot loses at most the in-flight window — resume then re-sends
//! only chunks whose bit is 0. This is the core differentiator:
//! "if it drops, it resumes" (docs/06-transfer-protocol.md).

use anyhow::Context;
use std::path::Path;

/// Packed bitset, 1 bit per chunk. Bit i = chunk i present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    bits: Vec<u8>,
    n: u64,
}

impl Bitmap {
    pub fn new(n_chunks: u64) -> Self {
        Self {
            bits: vec![0u8; ((n_chunks + 7) / 8) as usize],
            n: n_chunks,
        }
    }

    pub fn len(&self) -> u64 {
        self.n
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    pub fn get(&self, i: u64) -> bool {
        if i >= self.n {
            return false;
        }
        self.bits[(i / 8) as usize] & (1u8 << (i % 8)) != 0
    }

    pub fn set(&mut self, i: u64) {
        if i < self.n {
            self.bits[(i / 8) as usize] |= 1u8 << (i % 8);
        }
    }

    pub fn count_set(&self) -> u64 {
        (0..self.n).filter(|&i| self.get(i)).count() as u64
    }

    pub fn all_set(&self) -> bool {
        self.n > 0 && self.count_set() == self.n
    }

    /// Hex encoding for JSON transport (compact, no extra dep).
    pub fn to_hex(&self) -> String {
        self.bits.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn from_hex(hex: &str, n_chunks: u64) -> anyhow::Result<Self> {
        let mut bits = Vec::with_capacity(hex.len() / 2);
        let bytes = hex.as_bytes();
        if bytes.len() % 2 != 0 {
            anyhow::bail!("odd-length bitmap hex");
        }
        for pair in bytes.chunks(2) {
            let s = std::str::from_utf8(pair)?;
            bits.push(u8::from_str_radix(s, 16)?);
        }
        bits.resize(((n_chunks + 7) / 8) as usize, 0);
        Ok(Self { bits, n: n_chunks })
    }

    /// Persist raw packed bits (sidecar file `<name>.et-bitmap`).
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        std::fs::write(path, &self.bits)
            .with_context(|| format!("writing bitmap {}", path.display()))
    }

    pub fn load(path: &Path, n_chunks: u64) -> anyhow::Result<Self> {
        let bits = std::fs::read(path)
            .with_context(|| format!("reading bitmap {}", path.display()))?;
        let mut bm = Self::new(n_chunks);
        bm.bits = bits;
        bm.bits.resize(((n_chunks + 7) / 8) as usize, 0);
        Ok(bm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmap_roundtrip() {
        let mut b = Bitmap::new(10);
        b.set(0);
        b.set(9);
        assert!(b.get(0) && b.get(9) && !b.get(5));
        assert_eq!(b.count_set(), 2);
        let hex = b.to_hex();
        let b2 = Bitmap::from_hex(&hex, 10).unwrap();
        assert_eq!(b, b2);
    }

    #[test]
    fn bitmap_edges() {
        let empty = Bitmap::new(0);
        assert!(empty.is_empty() && !empty.all_set());
        let mut one = Bitmap::new(1);
        one.set(0);
        assert!(one.all_set());
        one.set(99); // out of range: ignored, no panic
        assert_eq!(one.count_set(), 1);
    }
}
