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
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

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

/// Send results, mirrored to Kotlin as a plain record.
#[derive(Debug, uniffi::Record)]
pub struct TransferStats {
    pub files: u32,
    pub bytes_sent: u64,
    pub chunks_sent: u64,
    pub chunks_skipped_resume: u64,
}

impl From<&transfer_core::transfer::SendStats> for TransferStats {
    fn from(s: &transfer_core::transfer::SendStats) -> Self {
        TransferStats {
            files: s.files as u32,
            bytes_sent: s.bytes_sent,
            chunks_sent: s.chunks_sent,
            chunks_skipped_resume: s.chunks_skipped_resume,
        }
    }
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

/// Send files to a peer `ip:port`. Blocking — call from a background thread.
/// Resumes automatically: only chunks missing at the receiver are sent.
#[uniffi::export]
pub fn send_files(paths: Vec<String>, peer: String) -> Result<TransferStats, FfiError> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let stats = runtime()?.block_on(transfer_core::transfer::send_files(
        &paths,
        &peer,
        CHUNK_SIZE,
    ))?;
    Ok(TransferStats::from(&stats))
}

/// Run the receiver loop on `port`, saving into `dir`. Blocks forever —
/// call from a background thread / foreground service, never the UI thread.
#[uniffi::export]
pub fn serve(dir: String, port: u16) -> Result<(), FfiError> {
    runtime()?.block_on(transfer_core::transfer::serve(PathBuf::from(dir), port))?;
    Ok(())
}

/// Handle exactly one incoming transfer on `port`, then return.
/// Embedders loop on this to react after each transfer completes.
#[uniffi::export]
pub fn serve_once(dir: String, port: u16) -> Result<(), FfiError> {
    runtime()?.block_on(transfer_core::transfer::serve_once(PathBuf::from(dir), port))?;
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
/// `sender_alias`/`sender_fingerprint` identify us to the receiver's
/// confirmation prompt / trust store.
#[uniffi::export]
pub fn start_send(
    paths: Vec<String>,
    peer: String,
    sender_alias: String,
    sender_fingerprint: String,
) -> Arc<TransferHandle> {
    spawn_handle(
        move |cancel, progress, _prepare| {
            let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
            let stats = runtime()?.block_on(transfer_core::transfer::send_files_with(
                &paths,
                &peer,
                CHUNK_SIZE,
                &cancel,
                &progress,
                &sender_alias,
                sender_fingerprint,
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
            runtime()?.block_on(transfer_core::transfer::serve_once_with(
                PathBuf::from(dir),
                port,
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
        })
    }));
    spawn_handle(
        move |cancel, progress, prepare| {
            runtime()?.block_on(transfer_core::transfer::serve_once_with(
                PathBuf::from(dir),
                port,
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
/// `fingerprint` is our stable device id (self-filter key).
#[uniffi::export]
pub fn start_discovery(
    alias: String,
    fingerprint: String,
    device_type: String,
) -> Arc<DiscoveryHandle> {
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

/// One-shot subnet sweep (~1 s): probe every host on the local /24 and
/// return peers that answered (excluding our own fingerprint).
/// Blocking — call from a background thread.
#[uniffi::export]
pub fn sweep_peers(own_fingerprint: String) -> Vec<PeerRecord> {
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
