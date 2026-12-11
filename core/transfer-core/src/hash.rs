//! Streaming BLAKE3 hashing (3–7 GB/s SIMD; never the bottleneck).
//! LocalSend-compat mode uses SHA-256 (P1); own mode uses BLAKE3.

use anyhow::Context;
use std::io::{Read, SeekFrom};
use std::path::Path;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// Hash a whole file from disk, streaming (never whole-file in RAM).
pub fn hash_file(path: &Path) -> anyhow::Result<String> {
    let mut f = std::fs::File::open(path)
        .with_context(|| format!("opening {}", path.display()))?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Hash the byte range [start, start+len) of an open tokio file.
pub async fn hash_range(
    file: &mut tokio::fs::File,
    start: u64,
    len: u64,
) -> anyhow::Result<String> {
    file.seek(SeekFrom::Start(start)).await?;
    let mut hasher = blake3::Hasher::new();
    let mut remaining = len;
    let mut buf = vec![0u8; 1024 * 1024];
    while remaining > 0 {
        let want = (remaining.min(buf.len() as u64)) as usize;
        let n = file.read(&mut buf[..want]).await?;
        if n == 0 {
            anyhow::bail!("unexpected EOF while hashing range");
        }
        hasher.update(&buf[..n]);
        remaining -= n as u64;
    }
    Ok(hasher.finalize().to_hex().to_string())
}
