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
    new_cancel_token, CancelToken, ProgressCallback, ProgressPhase, TransferProgress,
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

fn spawn_handle<F>(work: F) -> Arc<TransferHandle>
where
    F: FnOnce(CancelToken, Option<ProgressCallback>) -> Result<String, FfiError> + Send + 'static,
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
        let outcome = match work(thread_cancel, progress) {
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
#[uniffi::export]
pub fn start_send(paths: Vec<String>, peer: String) -> Arc<TransferHandle> {
    spawn_handle(move |cancel, progress| {
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        let stats = runtime()?.block_on(transfer_core::transfer::send_files_with(
            &paths,
            &peer,
            CHUNK_SIZE,
            &cancel,
            &progress,
        ))?;
        Ok(format!(
            "sent {} bytes in {} chunks ({} skipped via resume)",
            stats.bytes_sent, stats.chunks_sent, stats.chunks_skipped_resume
        ))
    })
}

/// Start a one-shot receive on a background thread; poll the returned handle.
#[uniffi::export]
pub fn start_serve_once(dir: String, port: u16) -> Arc<TransferHandle> {
    spawn_handle(move |cancel, progress| {
        runtime()?.block_on(transfer_core::transfer::serve_once_with(
            PathBuf::from(dir),
            port,
            &cancel,
            &progress,
        ))?;
        Ok("received transfer complete".to_string())
    })
}
