//! Wire types for EasyTransfer protocol v1 (see docs/protocol.md).
//!
//! LocalSend v2.2 compatibility endpoints are layered on top of this in
//! P1; P0 implements the own-mode binary/JSON framing used by the CLI:
//! u64-BE length-prefixed JSON messages, then raw chunk payloads.

use serde::{Deserialize, Serialize};

/// Default TCP port (shared with LocalSend-compat mode; path-negotiated).
pub const DEFAULT_PORT: u16 = 53317;
/// UDP multicast discovery group (pinned to 224.0.0.0/24 like LocalSend:
/// some Android NICs reject other multicast groups).
pub const MULTICAST_ADDR: &str = "224.0.0.167";
/// Chunk size (4 MiB).
pub const CHUNK_SIZE: u64 = 4 * 1024 * 1024;
/// Protocol tag sent with every session.
pub const PROTOCOL_TAG: &str = "easytransfer/1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub id: String,
    pub path: String,
    pub size: u64,
    pub file_type: String,
    /// Whole-file BLAKE3 (hex).
    pub blake3: String,
    /// Per-chunk BLAKE3 (hex), index order.
    pub chunk_hashes: Vec<String>,
    /// RFC3339 modified time (may be empty).
    #[serde(default)]
    pub mtime: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub transfer_id: String,
    pub chunk_size: u64,
    pub files: Vec<FileEntry>,
    /// Sender identity for receive-confirmation / trusted devices.
    /// Optional for wire compat with older senders.
    #[serde(default)]
    pub sender_alias: String,
    #[serde(default)]
    pub sender_fingerprint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrepareResponse {
    pub session_id: String,
    /// fileId -> hex-encoded packed chunk bitmap (bit=1 receiver HAS chunk).
    pub bitmaps: std::collections::HashMap<String, String>,
    pub accept: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkHeader {
    pub file_id: String,
    pub index: u64,
    pub len: u64,
    /// BLAKE3 hex of this chunk's bytes.
    pub hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ack {
    pub ok: bool,
    pub message: String,
}

pub fn chunk_count(size: u64, chunk_size: u64) -> u64 {
    if size == 0 {
        0
    } else {
        size.div_ceil(chunk_size)
    }
}

pub fn chunk_len(size: u64, chunk_size: u64, index: u64) -> u64 {
    let start = index * chunk_size;
    if start >= size {
        0
    } else {
        (size - start).min(chunk_size)
    }
}
