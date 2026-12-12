//! On-disk resume state: packed chunk bitmap + partial-file bookkeeping.
//!
//! The bitmap is persisted after accepted chunks (batched flush) so a
//! kill/reboot loses at most the in-flight window — resume then re-sends
//! only chunks whose bit is 0. This is the core differentiator:
//! "if it drops, it resumes" (docs/06-transfer-protocol.md).
//!
//! Sidecar format v2: a first-line JSON header binding the bitmap to
//! one specific transfer, then the raw packed-bit payload:
//! `{"v":2,"transfer_id":"...","size":N,"chunk_hashes_sha256":"<hex>"}\n`
//! where the hash is SHA-256 of `chunk_hashes.join(",")`. Loading with
//! a mismatched binding (or an old-format/missing/corrupt sidecar)
//! discards the bitmap and returns a fresh empty one, so resume state
//! from a different transfer/file can never be trusted.

use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Packed bitset, 1 bit per chunk. Bit i = chunk i present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    bits: Vec<u8>,
    n: u64,
    transfer_id: String,
    size: u64,
    chunk_hashes_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BitmapHeader {
    v: u32,
    transfer_id: String,
    size: u64,
    chunk_hashes_sha256: String,
}

fn chunk_hashes_sha256(chunk_hashes: &[String]) -> String {
    crate::crypto::sha256_hex(chunk_hashes.join(",").as_bytes())
}

impl Bitmap {
    /// Unbound bitmap (no transfer binding); used for wire `from_hex`
    /// transport and as a building block. Bound bitmaps are created
    /// via [`Bitmap::new_bound`] / [`Bitmap::bind`].
    pub fn new(n_chunks: u64) -> Self {
        Self {
            bits: vec![0u8; ((n_chunks + 7) / 8) as usize],
            n: n_chunks,
            transfer_id: String::new(),
            size: 0,
            chunk_hashes_sha256: chunk_hashes_sha256(&[]),
        }
    }

    /// Fresh empty bitmap bound to a specific transfer/file.
    pub fn new_bound(n_chunks: u64, transfer_id: &str, size: u64, chunk_hashes: &[String]) -> Self {
        let mut bm = Self::new(n_chunks);
        bm.bind(transfer_id, size, chunk_hashes);
        bm
    }

    /// Bind this bitmap to a specific transfer/file (recomputed
    /// chunk-hashes digest). Bits are left untouched.
    pub fn bind(&mut self, transfer_id: &str, size: u64, chunk_hashes: &[String]) {
        self.transfer_id = transfer_id.to_string();
        self.size = size;
        self.chunk_hashes_sha256 = chunk_hashes_sha256(chunk_hashes);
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
        let mut bm = Self::new(n_chunks);
        bm.bits = bits;
        bm.bits.resize(((n_chunks + 7) / 8) as usize, 0);
        Ok(bm)
    }

    /// Persist the v2 sidecar: JSON binding header line + packed bits.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let header = BitmapHeader {
            v: 2,
            transfer_id: self.transfer_id.clone(),
            size: self.size,
            chunk_hashes_sha256: self.chunk_hashes_sha256.clone(),
        };
        let mut bytes = serde_json::to_vec(&header).context("serializing bitmap header")?;
        bytes.push(b'\n');
        bytes.extend_from_slice(&self.bits);
        std::fs::write(path, &bytes).with_context(|| format!("writing bitmap {}", path.display()))
    }

    /// Load a v2 sidecar bound to (`transfer_id`, `size`,
    /// `chunk_hashes`). The chunk count is `chunk_hashes.len()`.
    ///
    /// Returns `(bitmap, valid)`: `valid == true` only when the file
    /// existed, parsed as a v2 header, and its binding matched the
    /// expected values exactly. On any mismatch / missing /
    /// old-format / corrupt file the returned bitmap is fresh, empty,
    /// and already bound to the expected transfer (so a subsequent
    /// `save` writes a correct v2 header).
    pub fn load(
        path: &Path,
        transfer_id: &str,
        size: u64,
        chunk_hashes: &[String],
    ) -> (Self, bool) {
        let n_chunks = chunk_hashes.len() as u64;
        let fresh = || Bitmap::new_bound(n_chunks, transfer_id, size, chunk_hashes);

        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(_) => return (fresh(), false),
        };
        let Some(newline) = bytes.iter().position(|&b| b == b'\n') else {
            return (fresh(), false);
        };
        let header: BitmapHeader = match serde_json::from_slice(&bytes[..newline]) {
            Ok(h) => h,
            Err(_) => return (fresh(), false),
        };
        if header.v != 2
            || header.transfer_id != transfer_id
            || header.size != size
            || header.chunk_hashes_sha256 != chunk_hashes_sha256(chunk_hashes)
        {
            return (fresh(), false);
        }
        let mut bm = fresh();
        bm.bits = bytes[newline + 1..].to_vec();
        bm.bits.resize(((n_chunks + 7) / 8) as usize, 0);
        (bm, true)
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

    fn hashes() -> Vec<String> {
        vec!["aa".to_string(), "bb".to_string(), "cc".to_string()]
    }

    fn tmp_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("et-bitmap-{name}-{}", std::process::id()))
    }

    #[test]
    fn bound_bitmap_roundtrips_valid() {
        let path = tmp_path("valid.et-bitmap");
        let mut bm = Bitmap::new_bound(3, "tid-1", 100, &hashes());
        bm.set(1);
        bm.save(&path).unwrap();

        // First line is the v2 binding header.
        let raw = std::fs::read(&path).unwrap();
        let nl = raw.iter().position(|&b| b == b'\n').unwrap();
        let header: serde_json::Value = serde_json::from_slice(&raw[..nl]).expect("header is JSON");
        assert_eq!(header["v"], 2);
        assert_eq!(header["transfer_id"], "tid-1");
        assert_eq!(header["size"], 100);

        let (loaded, valid) = Bitmap::load(&path, "tid-1", 100, &hashes());
        assert!(valid);
        assert!(loaded.get(1) && !loaded.get(0));
        assert_eq!(loaded.count_set(), 1);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn binding_mismatch_discards_bitmap() {
        let path = tmp_path("mismatch.et-bitmap");
        let mut bm = Bitmap::new_bound(3, "tid-1", 100, &hashes());
        bm.set(0);
        bm.set(2);
        bm.save(&path).unwrap();

        // Wrong transfer_id.
        let (loaded, valid) = Bitmap::load(&path, "tid-2", 100, &hashes());
        assert!(!valid);
        assert_eq!(loaded.count_set(), 0);

        // Wrong size.
        let (loaded, valid) = Bitmap::load(&path, "tid-1", 101, &hashes());
        assert!(!valid);
        assert_eq!(loaded.count_set(), 0);

        // Wrong chunk hashes.
        let other = vec!["aa".to_string(), "zz".to_string(), "cc".to_string()];
        let (loaded, valid) = Bitmap::load(&path, "tid-1", 100, &other);
        assert!(!valid);
        assert_eq!(loaded.count_set(), 0);

        // Missing file.
        let (loaded, valid) = Bitmap::load(&tmp_path("nope.et-bitmap"), "tid-1", 100, &hashes());
        assert!(!valid);
        assert_eq!(loaded.count_set(), 0);

        // The fresh bitmap returned on mismatch is bound to the new
        // transfer: saving it and reloading under the new binding works.
        let (mut fresh, _) = Bitmap::load(&path, "tid-2", 100, &hashes());
        fresh.set(1);
        fresh.save(&path).unwrap();
        let (reloaded, valid) = Bitmap::load(&path, "tid-2", 100, &hashes());
        assert!(valid);
        assert!(reloaded.get(1));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn old_format_sidecar_discards() {
        let path = tmp_path("old.et-bitmap");
        // Pre-v2 payload: raw packed bits only, no header line.
        std::fs::write(&path, [0b0000_0101u8, 0xff]).unwrap();
        let (loaded, valid) = Bitmap::load(&path, "tid-1", 100, &hashes());
        assert!(!valid);
        assert_eq!(loaded.count_set(), 0);
        let _ = std::fs::remove_file(&path);
    }
}
