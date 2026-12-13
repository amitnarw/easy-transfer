//! FFI surface: Rust engine → Kotlin (Android/TV now, iOS later).
//!
//! Coarse-grained calls only (docs/05-architecture.md "FFI rule"):
//! `send_files`, `serve`, `hash_file`, `engine_version` — never per-chunk
//! across the bridge; file bytes never enter Kotlin. Exports are blocking:
//! each builds a small current-thread tokio runtime and `block_on`s the
//! engine, so Kotlin must call from a background thread/coroutine.
//! `serve` blocks forever (accept loop) — run it in the foreground service.
//!
//! Progress snapshots / pause / cancel land once the Android shell needs
//! them; the engine entry points below stay stable.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use transfer_core::crypto::{Identity, TrustStore};
use transfer_core::protocol::CHUNK_SIZE;
use transfer_core::transfer::{
    new_cancel_token, CancelToken, PrepareCallback, ProgressCallback, ProgressPhase,
    TransferProgress,
};
use transfer_core::transfer::{
    PrepareFileInfo as EnginePrepareFileInfo, PrepareRequest as EnginePrepareRequest,
};

uniffi::setup_scaffolding!();

/// Error type crossing the FFI boundary (text carries the anyhow chain).
/// Field is named `text`, not `message`: a Kotlin subclass property named
/// `message` conflicts with `Throwable.message` in generated bindings.
#[derive(Debug, uniffi::Error)]
pub enum FfiError {
    Message { text: String },
}

impl fmt::Display for FfiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FfiError::Message { text } => write!(f, "{text}"),
        }
    }
}

impl std::error::Error for FfiError {}

impl From<anyhow::Error> for FfiError {
    fn from(e: anyhow::Error) -> Self {
        FfiError::Message {
            text: format!("{e:#}"),
        }
    }
}

fn runtime() -> Result<tokio::runtime::Runtime, FfiError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| FfiError::Message {
            text: e.to_string(),
        })
}

/// Lowercase hex encoding (no separators).
fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Hex decoding accepting upper- and lowercase; odd-length input and
/// non-hex characters are errors (surfaced via the handle outcome for
/// the `start_*_wan…` entry points).
fn hex_decode(s: &str, label: &str) -> Result<Vec<u8>, FfiError> {
    let err = |text: String| FfiError::Message { text };
    if s.len() % 2 != 0 {
        return Err(err(format!("{label} must have even-length hex, got {} chars", s.len())));
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(s.len() / 2);
    for i in (0..bytes.len()).step_by(2) {
        let hi = (bytes[i] as char)
            .to_digit(16)
            .ok_or_else(|| err(format!("{label} is not valid hex: {s:?}")))?;
        let lo = (bytes[i + 1] as char)
            .to_digit(16)
            .ok_or_else(|| err(format!("{label} is not valid hex: {s:?}")))?;
        out.push(((hi << 4) | lo) as u8);
    }
    Ok(out)
}

/// Standard base64 (RFC 4648, padded, `+`/`/` alphabet). Hand-rolled:
/// transfer-ffi has no `base64` dependency and the std library has none.
fn base64_standard_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        out.push(ALPHABET[(b[0] >> 2) as usize] as char);
        out.push(ALPHABET[(((b[0] & 0b11) << 4) | (b[1] >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(((b[1] & 0b1111) << 2) | (b[2] >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(b[2] & 0b111111) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Send results, mirrored to Kotlin as a plain record.
#[derive(Debug, uniffi::Record)]
pub struct TransferStats {
    pub files: u32,
    pub bytes_sent: u64,
    pub chunks_sent: u64,
    pub chunks_skipped_resume: u64,
    pub peer_fingerprint: String,
}

impl From<&transfer_core::transfer::SendStats> for TransferStats {
    fn from(s: &transfer_core::transfer::SendStats) -> Self {
        TransferStats {
            files: s.files as u32,
            bytes_sent: s.bytes_sent,
            chunks_sent: s.chunks_sent,
            chunks_skipped_resume: s.chunks_skipped_resume,
            peer_fingerprint: s.peer_fingerprint.clone(),
        }
    }
}

// ---------- global identity / trust store ----------

static IDENTITY: OnceLock<Identity> = OnceLock::new();
static TRUST_STORE: OnceLock<Mutex<TrustStore>> = OnceLock::new();

fn identity() -> Result<&'static Identity, String> {
    IDENTITY
        .get()
        .ok_or_else(|| "identity not initialized".to_string())
}

fn trust_store() -> Result<&'static Mutex<TrustStore>, String> {
    TRUST_STORE
        .get()
        .ok_or_else(|| "identity not initialized".to_string())
}

/// One trusted peer, mirrored to Kotlin as a plain record.
#[derive(Debug, Clone, uniffi::Record)]
pub struct TrustedRecord {
    pub fingerprint: String,
    pub alias: String,
    pub first_seen: i64,
    pub source: String,
}

impl From<&transfer_core::crypto::TrustedRecord> for TrustedRecord {
    fn from(r: &transfer_core::crypto::TrustedRecord) -> Self {
        TrustedRecord {
            fingerprint: r.fingerprint.clone(),
            alias: r.alias.clone(),
            first_seen: r.first_seen,
            source: r.source.clone(),
        }
    }
}

impl From<transfer_core::crypto::TrustedRecord> for TrustedRecord {
    fn from(r: transfer_core::crypto::TrustedRecord) -> Self {
        TrustedRecord {
            fingerprint: r.fingerprint,
            alias: r.alias,
            first_seen: r.first_seen,
            source: r.source,
        }
    }
}

/// Load (or create) this device's identity and trust store from
/// `data_dir`. Idempotent: a second call is a no-op returning `Ok(())`.
/// Must be called before any send/serve/discovery operation.
/// Errors use [`FfiError`] (not `String`): uniffi-bindgen 0.33 panics
/// on `Result<_, String>` ("unknown throw type").
#[uniffi::export]
pub fn init_identity(data_dir: String) -> Result<(), FfiError> {
    if IDENTITY.get().is_some() && TRUST_STORE.get().is_some() {
        return Ok(());
    }
    let path = Path::new(&data_dir);
    let identity = Identity::load_or_create(path)?;
    let trust_store = TrustStore::load(path)?;
    // If a concurrent call won the race, keep the winner's values.
    let _ = IDENTITY.set(identity);
    let _ = TRUST_STORE.set(Mutex::new(trust_store));
    Ok(())
}

/// Notify live direct (iroh) endpoints that the network changed.
/// Android shells call this from `ConnectivityManager` callbacks:
/// native code cannot observe default-network switches, and without
/// the notification an endpoint bound on Wi-Fi stalls after a
/// Wi-Fi→mobile switch (docs/15). Returns the number of live
/// endpoints notified (0 = none was bound). Call from a background
/// thread: endpoint re-probing may take a moment.
#[uniffi::export]
pub fn notify_network_change() -> u64 {
    match runtime() {
        Ok(rt) => rt.block_on(transfer_core::notify_network_change()) as u64,
        Err(_) => 0,
    }
}

/// Our TLS certificate fingerprint (hex), or "" if uninitialized.
#[uniffi::export]
pub fn device_fingerprint() -> String {
    IDENTITY
        .get()
        .map(|i| i.fingerprint().to_string())
        .unwrap_or_default()
}

/// Our stable device id, or "" if uninitialized.
#[uniffi::export]
pub fn device_id() -> String {
    IDENTITY
        .get()
        .map(|i| i.device_id().to_string())
        .unwrap_or_default()
}

/// Our raw Ed25519 public key as standard base64 (padded), or ""
/// if uninitialized. Mirrors the signaling `register` pubkey encoding.
#[uniffi::export]
pub fn device_public_key_b64() -> String {
    IDENTITY
        .get()
        .map(|i| base64_standard_encode(&i.public_key_bytes()))
        .unwrap_or_default()
}

/// Whether `fp` is in the trust store (false if uninitialized).
#[uniffi::export]
pub fn trust_is_trusted(fp: String) -> bool {
    let Some(store) = TRUST_STORE.get() else {
        return false;
    };
    match store.lock() {
        Ok(guard) => guard.is_trusted(&fp),
        Err(_) => false,
    }
}

/// Add `fp` to the trust store and persist it.
#[uniffi::export]
pub fn trust_add(fp: String, alias: String, source: String) -> Result<(), FfiError> {
    let store =
        trust_store().map_err(|text| FfiError::Message { text })?;
    let mut guard = store.lock().map_err(|e| FfiError::Message {
        text: format!("trust store lock poisoned: {e}"),
    })?;
    guard.trust(&fp, &alias, &source)?;
    Ok(())
}

/// List all trusted peers (empty if uninitialized).
#[uniffi::export]
pub fn trust_list() -> Vec<TrustedRecord> {
    let Some(store) = TRUST_STORE.get() else {
        return Vec::new();
    };
    let guard = match store.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    guard.list().iter().map(TrustedRecord::from).collect()
}

/// Engine version string (shown in diagnostics/about).
#[uniffi::export]
pub fn engine_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// BLAKE3 hex digest of a file (engine `hash_file`).
#[uniffi::export]
pub fn hash_file(path: String) -> Result<String, FfiError> {
    transfer_core::hash::hash_file(&PathBuf::from(path)).map_err(FfiError::from)
}

// ---------- WAN pairing: room / secret generation ----------

/// A fresh WAN room id + pairing secret (16 bytes each, lowercase hex).
#[derive(Debug, Clone, uniffi::Record)]
pub struct RoomSecret {
    pub room_hex: String,
    pub secret_hex: String,
}

/// Typed (human-transcribable) WAN pairing: the digits/phrase the user
/// sees/reads aloud, plus the hex room/secret bytes they derive.
#[derive(Debug, Clone, uniffi::Record)]
pub struct TypedPairingRecord {
    pub digits: String,
    pub phrase: String,
    pub room_hex: String,
    pub secret_hex: String,
}

/// Generate a fresh 128-bit WAN room id and 128-bit pairing secret.
#[uniffi::export]
pub fn new_room_secret() -> RoomSecret {
    let (room, secret) = transfer_core::transfer::new_room_secret();
    RoomSecret {
        room_hex: hex_encode(&room),
        secret_hex: hex_encode(&secret),
    }
}

/// Generate a fresh typed WAN pairing (digits + word phrase) and the
/// hex room/secret bytes they derive, for manual-entry flows.
#[uniffi::export]
pub fn generate_typed_pairing() -> TypedPairingRecord {
    let typed = transfer_core::crypto::wordlist::generate_typed_pairing();
    let room_hex = transfer_core::crypto::wordlist::typed_room_hex(&typed.digits);
    let secret_hex = transfer_core::crypto::wordlist::typed_secret_hex(&typed.phrase);
    TypedPairingRecord {
        digits: typed.digits,
        phrase: typed.phrase,
        room_hex,
        secret_hex,
    }
}

/// Send files to a peer `ip:port`. Blocking — call from a background thread.
/// Resumes automatically: only chunks missing at the receiver are sent.
#[uniffi::export]
pub fn send_files(paths: Vec<String>, peer: String) -> Result<TransferStats, FfiError> {
    let identity = identity().map_err(|text| FfiError::Message { text })?;
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let stats = runtime()?.block_on(transfer_core::transfer::send_files_with(
        &paths,
        &peer,
        identity,
        None,
        CHUNK_SIZE,
        &new_cancel_token(),
        &None,
        "",
    ))?;
    Ok(TransferStats::from(&stats))
}

/// Run the receiver loop on `port`, saving into `dir`. Blocks forever —
/// call from a background thread / foreground service, never the UI thread.
#[uniffi::export]
pub fn serve(dir: String, port: u16) -> Result<(), FfiError> {
    let identity = identity().map_err(|text| FfiError::Message { text })?;
    let dir = PathBuf::from(dir);
    let cancel = new_cancel_token();
    // The engine only offers one-shot receives now: loop, logging and
    // continuing past interrupted transfers (partials persist for
    // resume), like the old engine accept loop did.
    runtime()?.block_on(async {
        loop {
            match transfer_core::transfer::serve_once_with(
                dir.clone(),
                port,
                identity,
                &cancel,
                &None,
                &None,
            )
            .await
            {
                Ok(()) => eprintln!("[easy-transfer] transfer complete"),
                Err(e) => {
                    if cancel.load(Ordering::SeqCst) {
                        return Err(e);
                    }
                    eprintln!(
                        "[easy-transfer] transfer interrupted: {e:#} (listening again)"
                    );
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                }
            }
        }
    })?;
    Ok(())
}

/// Handle exactly one incoming transfer on `port`, then return.
/// Embedders loop on this to react after each transfer completes.
#[uniffi::export]
pub fn serve_once(dir: String, port: u16) -> Result<(), FfiError> {
    let identity = identity().map_err(|text| FfiError::Message { text })?;
    runtime()?.block_on(transfer_core::transfer::serve_once_with(
        PathBuf::from(dir),
        port,
        identity,
        &new_cancel_token(),
        &None,
        &None,
    ))?;
    Ok(())
}

// ---------- pollable handles: progress snapshots + cancel ----------

/// Point-in-time transfer state, polled by embedders (~2/sec is plenty).
#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct TransferSnapshot {
    /// "idle" | "sending" | "receiving"
    pub phase: String,
    pub current_file: String,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub chunks_done: u64,
    pub chunks_total: u64,
    pub finished: bool,
    /// Empty while running; then "ok: …" or "error: …"
    pub outcome: String,
}

/// A running transfer on a background thread. Poll [`TransferHandle::snapshot`]
/// for progress, call [`TransferHandle::cancel`] to abort cooperatively
/// (between chunks; partial state is kept for a later resume).
#[derive(Debug, uniffi::Object)]
pub struct TransferHandle {
    state: Arc<Mutex<TransferSnapshot>>,
    cancel: Arc<AtomicBool>,
}

#[uniffi::export]
impl TransferHandle {
    pub fn snapshot(&self) -> TransferSnapshot {
        self.state.lock().unwrap().clone()
    }

    pub fn is_finished(&self) -> bool {
        self.state.lock().unwrap().finished
    }

    pub fn outcome(&self) -> String {
        self.state.lock().unwrap().outcome.clone()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

fn spawn_handle<F>(work: F, prepare: Option<PrepareCallback>) -> Arc<TransferHandle>
where
    F: FnOnce(CancelToken, Option<ProgressCallback>, Option<PrepareCallback>) -> Result<String, FfiError>
        + Send
        + 'static,
{
    let state = Arc::new(Mutex::new(TransferSnapshot {
        phase: "idle".to_string(),
        ..Default::default()
    }));
    let cancel = new_cancel_token();
    let thread_state = state.clone();
    let thread_cancel = cancel.clone();
    std::thread::spawn(move || {
        let cb_state = thread_state.clone();
        let progress: Option<ProgressCallback> = Some(Arc::new(move |p: TransferProgress| {
            let mut s = cb_state.lock().unwrap();
            s.phase = match p.phase {
                ProgressPhase::Sending => "sending",
                ProgressPhase::Receiving => "receiving",
            }
            .to_string();
            s.current_file = p.current_file;
            s.bytes_done = p.bytes_done;
            s.bytes_total = p.bytes_total;
            s.chunks_done = p.chunks_done;
            s.chunks_total = p.chunks_total;
        }));
        let outcome = match work(thread_cancel, progress, prepare) {
            Ok(msg) => format!("ok: {msg}"),
            Err(e) => format!("error: {e}"),
        };
        let mut s = thread_state.lock().unwrap();
        s.finished = true;
        s.outcome = outcome;
    });
    Arc::new(TransferHandle { state, cancel })
}

/// Start a send on a background thread; poll the returned handle.
/// Our identity comes from the global [`init_identity`] state;
/// `sender_alias` identifies us to the receiver's confirmation prompt.
/// `expected_fingerprint` pins the peer's TLS certificate fingerprint:
/// `None` is TOFU (accept any), `Some(fp)` rejects any other peer.
#[uniffi::export]
pub fn start_send(
    paths: Vec<String>,
    peer: String,
    sender_alias: String,
    expected_fingerprint: Option<String>,
) -> Arc<TransferHandle> {
    spawn_handle(
        move |cancel, progress, _prepare| {
            let identity = identity().map_err(|text| FfiError::Message { text })?;
            let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
            let stats = runtime()?.block_on(transfer_core::transfer::send_files_with(
                &paths,
                &peer,
                identity,
                expected_fingerprint.as_deref(),
                CHUNK_SIZE,
                &cancel,
                &progress,
                &sender_alias,
            ))?;
            Ok(format!(
                "sent {} bytes in {} chunks ({} skipped via resume)",
                stats.bytes_sent, stats.chunks_sent, stats.chunks_skipped_resume
            ))
        },
        None,
    )
}

/// Start a WAN send on a background thread; poll the returned handle.
/// Like [`start_send`], but joins the room on the signaling server at
/// `signaling_url` using the hex room id / pairing secret (invalid hex
/// completes the handle immediately with an error outcome).
/// `sender_alias` identifies us to the receiver's confirmation prompt;
/// `expected_fingerprint: None` is TOFU, `Some(fp)` pins the peer.
#[uniffi::export]
pub fn start_send_wan(
    paths: Vec<String>,
    signaling_url: String,
    room_id_hex: String,
    secret_hex: String,
    sender_alias: String,
    device_type: String,
    expected_fingerprint: Option<String>,
) -> Arc<TransferHandle> {
    spawn_handle(
        move |cancel, progress, _prepare| {
            let identity = identity().map_err(|text| FfiError::Message { text })?;
            let room_id = hex_decode(&room_id_hex, "room_id_hex")?;
            let secret = hex_decode(&secret_hex, "secret_hex")?;
            let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
            let stats = runtime()?.block_on(transfer_core::transfer::send_files_wan(
                &paths,
                &signaling_url,
                &room_id,
                &secret,
                identity,
                &device_type,
                &sender_alias,
                expected_fingerprint.as_deref(),
                CHUNK_SIZE,
                &cancel,
                &progress,
            ))?;
            Ok(format!(
                "sent {} bytes in {} chunks ({} skipped via resume)",
                stats.bytes_sent, stats.chunks_sent, stats.chunks_skipped_resume
            ))
        },
        None,
    )
}

/// Like [`start_send_wan`], but after PAKE pairing tries a direct
/// (iroh) connection between the devices first, falling back to the
/// signaling tunnel when direct cannot be established (P3 Phase 3,
/// docs/15). Same arguments and outcome format as `start_send_wan`.
#[uniffi::export]
pub fn start_send_direct(
    paths: Vec<String>,
    signaling_url: String,
    room_id_hex: String,
    secret_hex: String,
    sender_alias: String,
    device_type: String,
    expected_fingerprint: Option<String>,
) -> Arc<TransferHandle> {
    spawn_handle(
        move |cancel, progress, _prepare| {
            let identity = identity().map_err(|text| FfiError::Message { text })?;
            let room_id = hex_decode(&room_id_hex, "room_id_hex")?;
            let secret = hex_decode(&secret_hex, "secret_hex")?;
            let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
            let stats = runtime()?.block_on(transfer_core::transfer::send_files_direct(
                &paths,
                &signaling_url,
                &room_id,
                &secret,
                identity,
                &device_type,
                &sender_alias,
                expected_fingerprint.as_deref(),
                CHUNK_SIZE,
                &cancel,
                &progress,
            ))?;
            Ok(format!(
                "sent {} bytes in {} chunks ({} skipped via resume)",
                stats.bytes_sent, stats.chunks_sent, stats.chunks_skipped_resume
            ))
        },
        None,
    )
}

/// Start a one-shot receive on a background thread; poll the returned handle.
#[uniffi::export]
pub fn start_serve_once(dir: String, port: u16) -> Arc<TransferHandle> {
    spawn_handle(
        move |cancel, progress, prepare| {
            let identity = identity().map_err(|text| FfiError::Message { text })?;
            runtime()?.block_on(transfer_core::transfer::serve_once_with(
                PathBuf::from(dir),
                port,
                identity,
                &cancel,
                &progress,
                &prepare,
            ))?;
            Ok("received transfer complete".to_string())
        },
        None,
    )
}

// ---------- receive confirmation callback ----------

/// One file in an incoming transfer, for the accept prompt.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PrepareFile {
    pub name: String,
    pub size: u64,
}

/// Incoming transfer presented to [`PrepareHandler`] before any bytes land.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PrepareRequest {
    pub peer: String,
    pub sender_alias: String,
    pub sender_fingerprint: String,
    pub transfer_id: String,
    pub files: Vec<PrepareFile>,
    pub total_bytes: u64,
    /// "lan", "wan" (P3 Phase 1+) or "wan-p2p" (Phase 3 direct).
    pub via: String,
}

/// Foreign-implemented receive-confirmation handler. Called (blocking, on
/// the receive thread) when a peer connects; return true to accept.
/// Implementations should time out and return false (reject).
#[uniffi::export(callback_interface)]
pub trait PrepareHandler: Send + Sync {
    fn on_prepare(&self, request: PrepareRequest) -> bool;
}

/// Like [`start_serve_once`], but every incoming transfer is first
/// presented to `handler`; rejection answers the sender in-band.
#[uniffi::export]
pub fn start_serve_once_gated(
    dir: String,
    port: u16,
    handler: Box<dyn PrepareHandler>,
) -> Arc<TransferHandle> {
    let handler: Arc<dyn PrepareHandler> = Arc::from(handler);
    let prepare: Option<PrepareCallback> = Some(Arc::new(move |req: EnginePrepareRequest| {
        let EnginePrepareRequest {
            peer,
            sender_alias,
            sender_fingerprint,
            transfer_id,
            files,
            via,
        } = req;
        let total_bytes: u64 = files.iter().map(|f| f.size).sum();
        handler.on_prepare(PrepareRequest {
            peer,
            sender_alias,
            sender_fingerprint,
            transfer_id,
            files: files
                .into_iter()
                .map(|f: EnginePrepareFileInfo| PrepareFile {
                    name: f.name,
                    size: f.size,
                })
                .collect(),
            total_bytes,
            via,
        })
    }));
    spawn_handle(
        move |cancel, progress, prepare| {
            let identity = identity().map_err(|text| FfiError::Message { text })?;
            runtime()?.block_on(transfer_core::transfer::serve_once_with(
                PathBuf::from(dir),
                port,
                identity,
                &cancel,
                &progress,
                &prepare,
            ))?;
            Ok("received transfer complete".to_string())
        },
        prepare,
    )
}

/// Like [`start_serve_once_gated`], but receives exactly one transfer
/// over WAN: register on the signaling server at `signaling_url`,
/// create the hex room, complete SPAKE2 pairing as host, then serve
/// via the tunnel (`PrepareRequest.via` is `"wan"`). Invalid hex room /
/// secret completes the handle immediately with an error outcome.
#[uniffi::export]
pub fn start_serve_wan_once_gated(
    dir: String,
    signaling_url: String,
    room_id_hex: String,
    secret_hex: String,
    device_type: String,
    alias: String,
    handler: Box<dyn PrepareHandler>,
) -> Arc<TransferHandle> {
    let handler: Arc<dyn PrepareHandler> = Arc::from(handler);
    let prepare: Option<PrepareCallback> = Some(Arc::new(move |req: EnginePrepareRequest| {
        let EnginePrepareRequest {
            peer,
            sender_alias,
            sender_fingerprint,
            transfer_id,
            files,
            via,
        } = req;
        let total_bytes: u64 = files.iter().map(|f| f.size).sum();
        handler.on_prepare(PrepareRequest {
            peer,
            sender_alias,
            sender_fingerprint,
            transfer_id,
            files: files
                .into_iter()
                .map(|f: EnginePrepareFileInfo| PrepareFile {
                    name: f.name,
                    size: f.size,
                })
                .collect(),
            total_bytes,
            via,
        })
    }));
    spawn_handle(
        move |cancel, progress, prepare| {
            let identity = identity().map_err(|text| FfiError::Message { text })?;
            let room_id = hex_decode(&room_id_hex, "room_id_hex")?;
            let secret = hex_decode(&secret_hex, "secret_hex")?;
            runtime()?.block_on(transfer_core::transfer::serve_wan_once(
                PathBuf::from(dir),
                &signaling_url,
                &room_id,
                &secret,
                identity,
                &device_type,
                &alias,
                &cancel,
                &progress,
                &prepare,
            ))?;
            Ok("received transfer complete".to_string())
        },
        prepare,
    )
}

/// Like [`start_serve_wan_once_gated`], but after PAKE pairing tries
/// to receive over a direct (iroh) connection first (`PrepareRequest.via`
/// is `"wan-p2p"` on that path), falling back to accepting over the
/// signaling tunnel when no direct connection arrives in time
/// (P3 Phase 3, docs/15).
#[uniffi::export]
pub fn start_serve_direct_once_gated(
    dir: String,
    signaling_url: String,
    room_id_hex: String,
    secret_hex: String,
    device_type: String,
    alias: String,
    handler: Box<dyn PrepareHandler>,
) -> Arc<TransferHandle> {
    let handler: Arc<dyn PrepareHandler> = Arc::from(handler);
    let prepare: Option<PrepareCallback> = Some(Arc::new(move |req: EnginePrepareRequest| {
        let EnginePrepareRequest {
            peer,
            sender_alias,
            sender_fingerprint,
            transfer_id,
            files,
            via,
        } = req;
        let total_bytes: u64 = files.iter().map(|f| f.size).sum();
        handler.on_prepare(PrepareRequest {
            peer,
            sender_alias,
            sender_fingerprint,
            transfer_id,
            files: files
                .into_iter()
                .map(|f: EnginePrepareFileInfo| PrepareFile {
                    name: f.name,
                    size: f.size,
                })
                .collect(),
            total_bytes,
            via,
        })
    }));
    spawn_handle(
        move |cancel, progress, prepare| {
            let identity = identity().map_err(|text| FfiError::Message { text })?;
            let room_id = hex_decode(&room_id_hex, "room_id_hex")?;
            let secret = hex_decode(&secret_hex, "secret_hex")?;
            runtime()?.block_on(transfer_core::transfer::serve_direct_once(
                PathBuf::from(dir),
                &signaling_url,
                &room_id,
                &secret,
                identity,
                &device_type,
                &alias,
                &cancel,
                &progress,
                &prepare,
            ))?;
            Ok("received transfer complete".to_string())
        },
        prepare,
    )
}

// ---------- discovery handle: announce/listen, poll peers ----------

/// One LAN peer for the UI peer-picker.
#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct PeerRecord {
    pub ip: String,
    pub alias: String,
    pub device_type: String,
    pub port: u16,
    pub fingerprint: String,
}

/// Running multicast discovery (announce + listen) on a background thread.
/// Poll [`DiscoveryHandle::peers`]; [`DiscoveryHandle::stop`] ends it
/// (within one 500 ms recv tick). Caller must hold an Android
/// MulticastLock while running, or multicast reception is dropped.
#[derive(Debug, uniffi::Object)]
pub struct DiscoveryHandle {
    peers: Arc<Mutex<Vec<PeerRecord>>>,
    running: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
}

#[uniffi::export]
impl DiscoveryHandle {
    pub fn peers(&self) -> Vec<PeerRecord> {
        self.peers.lock().unwrap().clone()
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

fn peer_record(peer: transfer_core::discovery::PeerInfo) -> PeerRecord {
    PeerRecord {
        ip: peer.ip,
        alias: peer.announce.alias,
        device_type: peer.announce.device_type,
        port: peer.announce.port,
        fingerprint: peer.announce.fingerprint,
    }
}

fn push_peer(peers: &Arc<Mutex<Vec<PeerRecord>>>, record: PeerRecord) {
    let mut list = peers.lock().unwrap();
    // Dedup by fingerprint when present (one entry per device even if
    // multicast/mDNS/sweep report different IPs for it), else ip+fp.
    list.retain(|p| {
        let same_device = if record.fingerprint.is_empty() {
            p.ip == record.ip && p.fingerprint == record.fingerprint
        } else {
            p.fingerprint == record.fingerprint
        };
        !same_device
    });
    list.push(record);
}

fn peer_callback(
    peers: Arc<Mutex<Vec<PeerRecord>>>,
) -> Option<transfer_core::discovery::PeerCallback> {
    Some(Arc::new(move |peer| {
        let record = peer_record(peer);
        push_peer(&peers, record);
    }))
}

/// Start announcing ourselves as (`alias`, `device_type`) and listening
/// for peers via multicast + mDNS browse (both feed [`DiscoveryHandle::peers`],
/// deduped). Also registers ourselves on mDNS for the handle's lifetime.
/// Our fingerprint (self-filter key) comes from the global identity
/// set by [`init_identity`] (empty if uninitialized).
#[uniffi::export]
pub fn start_discovery(alias: String, device_type: String) -> Arc<DiscoveryHandle> {
    let fingerprint = IDENTITY
        .get()
        .map(|i| i.fingerprint().to_string())
        .unwrap_or_default();
    let peers: Arc<Mutex<Vec<PeerRecord>>> = Arc::new(Mutex::new(Vec::new()));
    let running = Arc::new(AtomicBool::new(true));
    let cancel = new_cancel_token();

    let thread_peers = peers.clone();
    let thread_running = running.clone();
    let thread_cancel = cancel.clone();
    std::thread::spawn(move || {
        // mDNS registration lives as long as this discovery thread.
        let mdns_reg = transfer_core::discovery::mdns_register(
            &alias,
            &fingerprint,
            &device_type,
            transfer_core::protocol::DEFAULT_PORT,
        )
        .ok();
        // mDNS browse on its own blocking thread, same peer list.
        let mdns_peers = thread_peers.clone();
        let mdns_cancel = thread_cancel.clone();
        let own_fingerprint = fingerprint.clone();
        std::thread::spawn(move || {
            // mDNS browse also resolves our own service: filter self out
            // (multicast loop already self-filters in the engine).
            let cb_peers = mdns_peers;
            let cb: Option<transfer_core::discovery::PeerCallback> =
                Some(Arc::new(move |peer| {
                    if peer.announce.fingerprint == own_fingerprint {
                        return;
                    }
                    let record = peer_record(peer);
                    push_peer(&cb_peers, record);
                }));
            let _ = transfer_core::discovery::mdns_browse_blocking(&mdns_cancel, &cb);
        });

        let on_peer = peer_callback(thread_peers.clone());
        if let Ok(rt) = runtime() {
            let _ = rt.block_on(transfer_core::discovery::discovery_loop(
                alias,
                fingerprint,
                device_type,
                &thread_cancel,
                &on_peer,
            ));
        }
        if let Some(reg) = mdns_reg {
            reg.shutdown();
        }
        thread_running.store(false, Ordering::SeqCst);
    });

    Arc::new(DiscoveryHandle {
        peers,
        running,
        cancel,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip_and_case() {
        assert_eq!(hex_encode(&[0xab, 0x0c, 0x00, 0xff]), "ab0c00ff");
        assert_eq!(hex_decode("ab0c00ff", "x").unwrap(), vec![0xab, 0x0c, 0x00, 0xff]);
        assert_eq!(hex_decode("AB0C00FF", "x").unwrap(), vec![0xab, 0x0c, 0x00, 0xff]);
        assert!(hex_decode("abc", "x").is_err(), "odd length must err");
        assert!(hex_decode("zz", "x").is_err(), "non-hex must err");
        assert!(hex_decode("", "x").unwrap().is_empty());
    }

    #[test]
    fn base64_standard_vectors() {
        // RFC 4648 test vectors.
        assert_eq!(base64_standard_encode(b""), "");
        assert_eq!(base64_standard_encode(b"f"), "Zg==");
        assert_eq!(base64_standard_encode(b"fo"), "Zm8=");
        assert_eq!(base64_standard_encode(b"foo"), "Zm9v");
        assert_eq!(base64_standard_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_standard_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_standard_encode(b"foobar"), "Zm9vYmFy");
        // 32-byte key: 44 chars with one pad.
        let enc = base64_standard_encode(&[0u8; 32]);
        assert_eq!(enc.len(), 44);
        assert_eq!(enc, "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=");
    }
}

/// One-shot subnet sweep (~1 s): probe every host on the local /24 and
/// return peers that answered (excluding our own fingerprint).
/// Blocking — call from a background thread.
#[uniffi::export]
pub fn sweep_peers() -> Vec<PeerRecord> {
    let own_fingerprint = IDENTITY
        .get()
        .map(|i| i.fingerprint().to_string())
        .unwrap_or_default();
    let found: Arc<Mutex<Vec<PeerRecord>>> = Arc::new(Mutex::new(Vec::new()));
    let cb = peer_callback(found.clone());
    if let Ok(rt) = runtime() {
        let _ = rt.block_on(transfer_core::discovery::sweep_subnet(
            &new_cancel_token(),
            &cb,
            &own_fingerprint,
        ));
    }
    let peers = found.lock().unwrap().clone();
    peers
}

// ---------- Android JNI context for iroh DNS (P3 hardening, docs/15) ----------

/// Whether the Android JNI context has been installed. Guard is
/// load-bearing, not just tidiness: the callee chain ends in
/// `ndk_context::initialize_android_context`, which asserts the context
/// was not already initialized — a second install would panic across
/// the JNI boundary. The Kotlin side also dedupes (`NativeBridge`),
/// this is the belt-and-braces native half.
#[cfg(target_os = "android")]
static ANDROID_JNI_CONTEXT_INSTALLED: AtomicBool = AtomicBool::new(false);

/// Install the JVM + Application context that iroh 1.7.0's default
/// `DnsResolver` needs on Android to read system DNS servers via JNI
/// (`iroh::dns::install_android_jni_context` → `ndk_context`).
///
/// Called from Kotlin `dev.easytransfer.NativeBridge.installIrohContext`
/// with `applicationContext` at startup, before any iroh endpoint is
/// bound. Deliberately NOT `JNI_OnLoad`: this library is loaded via
/// JNA for UniFFI and exports no `JNI_OnLoad`; the explicit
/// Kotlin-passed global ref is the designed route.
///
/// The passed local ref is promoted to a global ref and intentionally
/// leaked (`Global::into_raw`): `ndk_context` stores the raw pointer
/// and must be able to use it from arbitrary native threads for the
/// life of the process, long after this call's local frame is gone.
/// The Application context itself lives for the process lifetime, and
/// the leaked global ref pins it.
///
/// Idempotent: repeat calls are no-ops (see the guard above). Entirely
/// absent off Android (no symbol exported).
///
/// # Safety (callee contract)
///
/// `iroh::dns::install_android_jni_context` is `unsafe`: both pointers
/// must remain valid until process exit. The JavaVM pointer comes from
/// `GetJavaVM` on a live JNI call (valid process-wide in Android's
/// single-VM-per-process model); the context pointer is the leaked
/// global ref above. A null/failed global-ref creation errors out
/// before the call and resets the guard so a retry can succeed.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_easytransfer_NativeBridge_installIrohContext<'local>(
    mut unowned_env: jni::EnvUnowned<'local>,
    _class: jni::objects::JClass<'local>,
    context: jni::objects::JObject<'local>,
) {
    let outcome = unowned_env.with_env(|env| -> Result<(), jni::errors::Error> {
        if ANDROID_JNI_CONTEXT_INSTALLED
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Ok(());
        }
        let install = (|| -> Result<(), jni::errors::Error> {
            let vm = env.get_java_vm()?;
            let global_context = env.new_global_ref(&context)?;
            let context_ptr = global_context.into_raw();
            // SAFETY: see the callee contract in this function's docs.
            unsafe {
                iroh::dns::install_android_jni_context(
                    vm.get_raw().cast(),
                    context_ptr.cast(),
                );
            }
            Ok(())
        })();
        if install.is_err() {
            // Nothing was installed: allow a later call to retry.
            ANDROID_JNI_CONTEXT_INSTALLED.store(false, Ordering::SeqCst);
        }
        install
    });
    outcome.resolve::<jni::errors::ThrowRuntimeExAndDefault>();
}
