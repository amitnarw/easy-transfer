//! EasyTransfer engine library.
//!
//! One implementation of discovery, protocol, chunking, resume, hashing
//! and transports, linked in-process into every shell:
//! Kotlin/Compose (Android/TV/iOS) via UniFFI, Tauri (desktop), and the
//! headless CLI. See `docs/05-architecture.md` and `docs/protocol.md`.

pub mod crypto;
#[cfg(feature = "direct-iroh")]
pub(crate) mod direct;
pub mod discovery;
pub mod hash;
pub mod protocol;
pub mod signaling;
pub mod store;
pub mod transfer;
pub mod tunnel;

pub use protocol::{FileEntry, Manifest, CHUNK_SIZE, DEFAULT_PORT};
pub use store::Bitmap;
pub use transfer::{new_room_secret, room_id_hex, send_files_wan, serve_wan_once};
#[cfg(feature = "direct-iroh")]
pub use direct::notify_network_change;
#[cfg(feature = "direct-iroh")]
pub use transfer::{send_files_direct, serve_direct_once};
