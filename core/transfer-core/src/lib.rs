//! EasyTransfer engine library.
//!
//! One implementation of discovery, protocol, chunking, resume, hashing
//! and transports, linked in-process into every shell:
//! Kotlin/Compose (Android/TV/iOS) via UniFFI, Tauri (desktop), and the
//! headless CLI. See `docs/05-architecture.md` and `docs/protocol.md`.

pub mod crypto;
pub mod discovery;
pub mod hash;
pub mod protocol;
pub mod store;
pub mod transfer;

pub use protocol::{FileEntry, Manifest, CHUNK_SIZE, DEFAULT_PORT};
pub use store::Bitmap;
