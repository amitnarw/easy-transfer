//! FFI surface: Rust engine → Kotlin (Android/TV now, iOS later).
//!
//! P1 plan (docs/05-architecture.md): UniFFI 0.33 generates Kotlin
//! bindings from this crate; coarse-grained calls only
//! (`start_send`, `accept`, `pause`, `cancel`, `TransferSnapshot`) —
//! never per-chunk across the bridge. Android builds via `cargo-ndk`
//! (`cdylib` per ABI); iOS via `staticlib` + cinterop.
//!
//! Until P1 this crate is a thin re-export so the workspace builds
//! with a stock toolchain everywhere.

pub use transfer_core::*;

/// Engine version string (shown in `register` / diagnostics).
pub fn engine_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
