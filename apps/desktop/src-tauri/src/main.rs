#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, State, WindowEvent};
use transfer_core::crypto::wordlist;
use transfer_core::crypto::{Identity, TrustStore};
use transfer_core::discovery::{local_ipv4, PeerCallback, PeerInfo, QrPayload};
use transfer_core::protocol::{CHUNK_SIZE, DEFAULT_PORT};
use transfer_core::transfer::{
    new_cancel_token, CancelToken, PrepareCallback, PrepareRequest as EnginePrepareRequest,
    ProgressCallback, ProgressPhase, TransferProgress,
};

const PREPARE_TIMEOUT: Duration = Duration::from_secs(120);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------- event payloads (contract with the frontend) ----------

#[derive(Debug, Clone, Serialize)]
struct TransferProgressEvent {
    id: String,
    kind: String,
    phase: String,
    message: String,
    files_total: u64,
    files_done: u64,
    chunks_total: u64,
    chunks_done: u64,
    bytes_done: u64,
    bytes_total: u64,
    done: bool,
    ok: bool,
}

#[derive(Debug, Clone, Serialize)]
struct PrepareFileEvent {
    name: String,
    size: u64,
}

#[derive(Debug, Clone, Serialize)]
struct PrepareRequestEvent {
    request_id: String,
    sender_alias: String,
    sender_fingerprint: String,
    peer: String,
    files: Vec<PrepareFileEvent>,
    total_bytes: u64,
    via: String,
}

#[derive(Debug, Clone, Serialize)]
struct LogEvent {
    message: String,
}

fn emit_log(app: &tauri::AppHandle, message: impl Into<String>) {
    let _ = app.emit("transfer-log", LogEvent { message: message.into() });
}

#[derive(Debug, Clone, Serialize)]
struct PeerFoundEvent {
    alias: String,
    device_type: String,
    ip: String,
    port: u16,
    fingerprint: String,
    // Exactly one of "multicast" | "mDNS" | "sweep".
    via: String,
}

/// Engine peer callback → `peer-found` events. Mirrors the FFI peer
/// mapping (`peer.announce.*` + `peer.ip`); the engine already
/// self-filters in `discovery_loop`/`sweep_subnet`, and mDNS browse
/// does not, so filter our own fingerprint here uniformly.
fn make_peer_callback(
    app: tauri::AppHandle,
    own_fingerprint: String,
    via: &'static str,
) -> Option<PeerCallback> {
    Some(Arc::new(move |peer: PeerInfo| {
        if !own_fingerprint.is_empty() && peer.announce.fingerprint == own_fingerprint {
            return;
        }
        let event = PeerFoundEvent {
            alias: peer.announce.alias.clone(),
            device_type: peer.announce.device_type.clone(),
            ip: peer.ip.clone(),
            port: peer.announce.port,
            fingerprint: peer.announce.fingerprint.clone(),
            via: via.to_string(),
        };
        let _ = app.emit("peer-found", event);
    }))
}

// ---------- shared state ----------

#[allow(dead_code)] // `trust` is acted on in `respond_prepare` before sending
struct PrepareDecision {
    accept: bool,
    trust: bool,
}

struct PendingPrepare {
    fingerprint: String,
    sender_alias: String,
    sender: std::sync::mpsc::Sender<PrepareDecision>,
}

/// One finished (or failed) transfer in the on-device History
/// journal (`transfer_history.json` in the app config dir), newest
/// first. Written by `Reporter::finish` so tray/background
/// completions are recorded even with the window hidden.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct HistoryEntry {
    ts_ms: i64,
    /// "sent" | "received".
    direction: String,
    ok: bool,
    /// Other device's name (or address / fallback label).
    peer: String,
    /// File names transferred (just names, never full paths).
    files: Vec<String>,
    total_bytes: u64,
    /// Receive dir for received entries, "" for sends.
    dest: String,
}

const HISTORY_CAP: usize = 200;

fn history_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn history_path(shared: &SharedState) -> Option<PathBuf> {
    lock(&shared.config_dir)
        .as_ref()
        .map(|dir| dir.join("transfer_history.json"))
}

fn write_history(shared: &SharedState) {
    let entries = lock(&shared.history).clone();
    if let Some(path) = history_path(shared) {
        if let Ok(text) = serde_json::to_string(&entries) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }
}

fn record_history(shared: &SharedState, entry: HistoryEntry) {
    {
        let mut list = lock(&shared.history);
        list.insert(0, entry);
        list.truncate(HISTORY_CAP);
    }
    write_history(shared);
}

fn load_history(shared: &SharedState) {
    if let Some(path) = history_path(shared) {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(mut entries) = serde_json::from_str::<Vec<HistoryEntry>>(&text) {
                entries.truncate(HISTORY_CAP);
                *lock(&shared.history) = entries;
            }
        }
    }
}

#[cfg(test)]
mod history_tests {
    use super::*;

    fn entry(ts_ms: i64, ok: bool) -> HistoryEntry {
        HistoryEntry {
            ts_ms,
            direction: "sent".to_string(),
            ok,
            peer: "Pixel".to_string(),
            files: vec!["a.bin".to_string()],
            total_bytes: 42,
            dest: String::new(),
        }
    }

    #[test]
    fn history_persists_newest_first_and_clears() {
        let dir = std::env::temp_dir().join(format!(
            "et-history-test-{}-{}",
            std::process::id(),
            history_now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let shared = SharedState {
            config_dir: Mutex::new(Some(dir.clone())),
            ..SharedState::default()
        };
        record_history(&shared, entry(100, true));
        record_history(&shared, entry(200, false));
        record_history(&shared, entry(300, true));

        let listed = lock(&shared.history).clone();
        assert_eq!(listed.len(), 3);
        assert_eq!(listed[0].ts_ms, 300);
        assert!(!listed[1].ok);
        assert_eq!(listed[2].ts_ms, 100);

        // A fresh state loads the same journal from disk.
        let fresh = SharedState {
            config_dir: Mutex::new(Some(dir.clone())),
            ..SharedState::default()
        };
        load_history(&fresh);
        let loaded = lock(&fresh.history).clone();
        assert_eq!(loaded.len(), 3);
        assert_eq!(loaded[0].peer, "Pixel");
        assert_eq!(loaded[0].files, vec!["a.bin".to_string()]);

        // Clear persists an empty journal.
        lock(&fresh.history).clear();
        write_history(&fresh);
        let fresh2 = SharedState {
            config_dir: Mutex::new(Some(dir)),
            ..SharedState::default()
        };
        load_history(&fresh2);
        assert!(lock(&fresh2.history).is_empty());
    }

    #[test]
    fn history_caps_at_limit() {
        let shared = SharedState::default();
        for i in 0..(HISTORY_CAP as i64 + 5) {
            record_history(&shared, entry(i, true));
        }
        let list = lock(&shared.history);
        assert_eq!(list.len(), HISTORY_CAP);
        assert_eq!(list[0].ts_ms, HISTORY_CAP as i64 + 4);
    }
}

#[derive(Default)]
struct SharedState {
    transfers: Mutex<HashMap<String, CancelToken>>,
    pending_prepare: Mutex<HashMap<String, PendingPrepare>>,
    config_dir: Mutex<Option<PathBuf>>,
    identity: Mutex<Option<Identity>>,
    trust: Mutex<Option<TrustStore>>,
    history: Mutex<Vec<HistoryEntry>>,
    counter: AtomicU64,
    // Files passed on the command line at startup (Explorer "Send with
    // EasyTransfer" verb, argv %1). Drained once by `take_pending_files`.
    pending_files: Mutex<Vec<String>>,
}

struct AppState(Arc<SharedState>);

impl AppState {
    fn shared(&self) -> Arc<SharedState> {
        self.0.clone()
    }
}

fn next_id(shared: &SharedState, prefix: &str) -> String {
    format!("{prefix}-{}", shared.counter.fetch_add(1, Ordering::SeqCst) + 1)
}

fn cancel_by_id(shared: &SharedState, id: &str) -> Result<(), String> {
    let token = lock(&shared.transfers)
        .get(id)
        .cloned()
        .ok_or_else(|| format!("unknown transfer id: {id}"))?;
    token.store(true, Ordering::SeqCst);
    Ok(())
}

// ---------- identity & trusted senders (engine TrustStore persists itself) ----------

fn identity(shared: &SharedState) -> Result<Identity, String> {
    lock(&shared.identity)
        .clone()
        .ok_or_else(|| "identity not initialized".to_string())
}

fn is_trusted(shared: &SharedState, fingerprint: &str) -> bool {
    !fingerprint.is_empty()
        && lock(&shared.trust)
            .as_ref()
            .map_or(false, |store| store.is_trusted(fingerprint))
}

// ---------- progress reporting ----------

fn phase_str(phase: ProgressPhase) -> &'static str {
    match phase {
        ProgressPhase::Sending => "sending",
        ProgressPhase::Receiving => "receiving",
    }
}

/// Turns engine progress callbacks into throttled `transfer-progress`
/// events. The engine has no per-file counters, so `files_done` tracks
/// distinct `current_file` transitions and is corrected to the total on
/// the final event.
struct Reporter {
    app: tauri::AppHandle,
    id: String,
    kind: String,
    files_total: Arc<Mutex<u64>>,
    inner: Mutex<ProgressInner>,
    /// History journal state: shared store + what to write at finish.
    /// Sends set peer/files/total up front; receives start anonymous
    /// and the prepare callback fills them via `set_history`.
    shared: Arc<SharedState>,
    hist_peer: Mutex<String>,
    hist_files: Mutex<Vec<String>>,
    hist_bytes: Mutex<u64>,
    hist_dest: String,
}

struct ProgressInner {
    last_emit: Option<Instant>,
    snapshot: Option<TransferProgress>,
    current_file: String,
    completed_files: HashSet<String>,
}

impl Reporter {
    fn new(
        app: tauri::AppHandle,
        id: String,
        kind: String,
        files_total: Arc<Mutex<u64>>,
        shared: Arc<SharedState>,
        peer: String,
        dest: String,
    ) -> Self {
        Reporter {
            app,
            id,
            kind,
            files_total,
            inner: Mutex::new(ProgressInner {
                last_emit: None,
                snapshot: None,
                current_file: String::new(),
                completed_files: HashSet::new(),
            }),
            shared,
            hist_peer: Mutex::new(peer),
            hist_files: Mutex::new(Vec::new()),
            hist_bytes: Mutex::new(0),
            hist_dest: dest,
        }
    }

    /// Fill the History fields (prepare callback for receives; send
    /// commands pass the picked files before spawning).
    fn set_history(&self, peer: &str, files: Vec<String>, total_bytes: u64) {
        *lock(&self.hist_peer) = peer.to_string();
        *lock(&self.hist_files) = files;
        *lock(&self.hist_bytes) = total_bytes;
    }

    fn default_phase(&self) -> &'static str {
        if self.kind == "send" {
            "sending"
        } else {
            "receiving"
        }
    }

    fn emit_event(&self, event: TransferProgressEvent) {
        let _ = self.app.emit("transfer-progress", event);
    }

    fn files_done(inner: &ProgressInner, files_total: u64) -> u64 {
        let done = inner.completed_files.len() as u64;
        if files_total > 0 {
            done.min(files_total)
        } else {
            done
        }
    }

    fn on_progress(&self, progress: TransferProgress) {
        let files_total = *lock(&self.files_total);
        let event = {
            let mut inner = lock(&self.inner);
            let prev_file = inner.current_file.clone();
            if !prev_file.is_empty() && prev_file != progress.current_file {
                inner.completed_files.insert(prev_file);
            }
            inner.current_file = progress.current_file.clone();
            inner.snapshot = Some(progress.clone());
            if let Some(last) = inner.last_emit {
                if last.elapsed() < PROGRESS_INTERVAL {
                    return;
                }
            }
            inner.last_emit = Some(Instant::now());
            TransferProgressEvent {
                id: self.id.clone(),
                kind: self.kind.clone(),
                phase: phase_str(progress.phase).to_string(),
                message: progress.current_file.clone(),
                files_total,
                files_done: Self::files_done(&inner, files_total),
                chunks_total: progress.chunks_total,
                chunks_done: progress.chunks_done,
                bytes_done: progress.bytes_done,
                bytes_total: progress.bytes_total,
                done: false,
                ok: false,
            }
        };
        self.emit_event(event);
    }

    fn emit_started(&self, message: &str) {
        self.emit_event(TransferProgressEvent {
            id: self.id.clone(),
            kind: self.kind.clone(),
            phase: self.default_phase().to_string(),
            message: message.to_string(),
            files_total: *lock(&self.files_total),
            files_done: 0,
            chunks_total: 0,
            chunks_done: 0,
            bytes_done: 0,
            bytes_total: 0,
            done: false,
            ok: false,
        });
    }

    fn finish(&self, ok: bool, message: String) {
        let files_total = *lock(&self.files_total);
        #[allow(unused_assignments)]
        let mut snapshot_file = String::new();
        let event = {
            let inner = lock(&self.inner);
            snapshot_file = inner
                .snapshot
                .as_ref()
                .map(|s| s.current_file.clone())
                .unwrap_or_default();
            let files_done = if ok {
                files_total
            } else {
                Self::files_done(&inner, files_total)
            };
            match &inner.snapshot {
                Some(snapshot) => TransferProgressEvent {
                    id: self.id.clone(),
                    kind: self.kind.clone(),
                    phase: phase_str(snapshot.phase).to_string(),
                    message,
                    files_total,
                    files_done,
                    chunks_total: snapshot.chunks_total,
                    chunks_done: if ok {
                        snapshot.chunks_total
                    } else {
                        snapshot.chunks_done
                    },
                    bytes_done: if ok {
                        snapshot.bytes_total
                    } else {
                        snapshot.bytes_done
                    },
                    bytes_total: snapshot.bytes_total,
                    done: true,
                    ok,
                },
                None => TransferProgressEvent {
                    id: self.id.clone(),
                    kind: self.kind.clone(),
                    phase: self.default_phase().to_string(),
                    message,
                    files_total,
                    files_done,
                    chunks_total: 0,
                    chunks_done: 0,
                    bytes_done: 0,
                    bytes_total: 0,
                    done: true,
                    ok,
                },
            }
        };
        // Journal into History. Probe-only cycles (no files known, no
        // snapshot activity) are skipped so idle waiting never spams
        // the list; real sends/receives always have a prepare or a
        // picked-file list behind them.
        {
            let hist_files = lock(&self.hist_files).clone();
            let hist_peer = lock(&self.hist_peer).clone();
            let hist_bytes = *lock(&self.hist_bytes);
            let files_final = if !hist_files.is_empty() {
                hist_files
            } else if !snapshot_file.is_empty() {
                vec![snapshot_file]
            } else {
                Vec::new()
            };
            if !files_final.is_empty() || event.files_total > 0 {
                record_history(
                    &self.shared,
                    HistoryEntry {
                        ts_ms: history_now_ms(),
                        direction: if self.kind == "send" {
                            "sent".to_string()
                        } else {
                            "received".to_string()
                        },
                        ok,
                        peer: if hist_peer.trim().is_empty() {
                            "Other device".to_string()
                        } else {
                            hist_peer
                        },
                        files: files_final,
                        total_bytes: hist_bytes.max(event.bytes_total),
                        dest: self.hist_dest.clone(),
                    },
                );
                let _ = self.app.emit("history-changed", ());
            }
        }
        self.emit_event(event);
    }

    fn has_snapshot(&self) -> bool {
        lock(&self.inner).snapshot.is_some()
    }
}

fn make_progress_callback(reporter: Arc<Reporter>) -> Option<ProgressCallback> {
    Some(Arc::new(move |progress: TransferProgress| {
        reporter.on_progress(progress);
    }))
}

// ---------- receive confirmation bridge ----------

/// Engine prepare callbacks are synchronous, so this bridges to the
/// frontend: emit `prepare-request`, register a std mpsc sender for
/// `respond_prepare`, and block the calling thread on the matching
/// receiver with a 120 s timeout. Timeout or expiry rejects the
/// transfer. A direct std channel is used (no async forwarder task):
/// a tokio oneshot + spawned bridge task deadlocked in testing — the
/// spawned task never ran while the callback thread was blocked, so
/// decisions only took effect via the timeout fallback.
fn make_prepare_callback(
    app: tauri::AppHandle,
    shared: Arc<SharedState>,
    files_total: Arc<Mutex<u64>>,
    reporter: Option<Arc<Reporter>>,
) -> Option<PrepareCallback> {
    Some(Arc::new(move |req: EnginePrepareRequest| {
        *lock(&files_total) = req.files.len() as u64;
        // Name the other device + files for the History journal
        // (recorded by Reporter::finish when this cycle settles).
        if let Some(rep) = &reporter {
            rep.set_history(
                &req.sender_alias,
                req.files.iter().map(|f| f.name.clone()).collect(),
                req.files.iter().map(|f| f.size).sum(),
            );
        }
        if is_trusted(&shared, &req.sender_fingerprint) {
            emit_log(
                &app,
                format!(
                    "[easy-transfer] auto-accepting transfer from trusted {} ({})",
                    req.sender_alias, req.sender_fingerprint
                ),
            );
            return true;
        }

        let request_id = next_id(&shared, "prepare");
        let (sender, receiver) = std::sync::mpsc::channel::<PrepareDecision>();
        lock(&shared.pending_prepare).insert(
            request_id.clone(),
            PendingPrepare {
                fingerprint: req.sender_fingerprint.clone(),
                sender_alias: req.sender_alias.clone(),
                sender,
            },
        );

        let total_bytes: u64 = req.files.iter().map(|f| f.size).sum();
        let event = PrepareRequestEvent {
            request_id: request_id.clone(),
            sender_alias: req.sender_alias.clone(),
            sender_fingerprint: req.sender_fingerprint.clone(),
            peer: req.peer.clone(),
            via: req.via.clone(),
            files: req
                .files
                .iter()
                .map(|f| PrepareFileEvent {
                    name: f.name.clone(),
                    size: f.size,
                })
                .collect(),
            total_bytes,
        };
        let _ = app.emit("prepare-request", event);
        emit_log(
            &app,
            format!(
                "[easy-transfer] incoming transfer from {} ({}): {} file(s), {total_bytes} bytes — awaiting confirmation",
                req.sender_alias,
                req.peer,
                req.files.len()
            ),
        );

        let accepted = match receiver.recv_timeout(PREPARE_TIMEOUT) {
            Ok(decision) => decision.accept,
            Err(_) => {
                lock(&shared.pending_prepare).remove(&request_id);
                false
            }
        };
        emit_log(
            &app,
            if accepted {
                format!(
                    "[easy-transfer] accepted transfer from {}",
                    req.sender_alias
                )
            } else {
                format!(
                    "[easy-transfer] rejected transfer from {}",
                    req.sender_alias
                )
            },
        );
        accepted
    }))
}

// ---------- Tauri commands ----------

#[tauri::command]
fn history_list(state: State<'_, AppState>) -> Result<Vec<HistoryEntry>, String> {
    Ok(lock(&state.shared().history).clone())
}

#[tauri::command]
fn history_clear(state: State<'_, AppState>) -> Result<(), String> {
    let shared = state.shared();
    lock(&shared.history).clear();
    write_history(&shared);
    Ok(())
}

#[tauri::command]
fn engine_version() -> String {
    format!("transfer-core (port {DEFAULT_PORT})")
}

#[tauri::command]
fn device_fingerprint(state: State<'_, AppState>) -> Result<String, String> {
    Ok(identity(&state.shared())?.fingerprint().to_string())
}

#[tauri::command]
async fn hash_file(path: String) -> Result<String, String> {
    if path.trim().is_empty() {
        return Err("empty path".into());
    }
    tokio::task::spawn_blocking(move || transfer_core::hash::hash_file(Path::new(&path)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}

/// Byte size of a file (recursive sum for a directory); None when the path
/// cannot be stat'ed. Used by the GUI's WAN relay-size warning so it can
/// skip (never guess) when sizes are unavailable.
fn path_size(path: &Path) -> Option<u64> {
    let md = std::fs::metadata(path).ok()?;
    if md.is_file() {
        return Some(md.len());
    }
    if md.is_dir() {
        let mut total: u64 = 0;
        let mut stack = vec![path.to_path_buf()];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).ok()?.flatten() {
                let p = entry.path();
                let m = std::fs::metadata(&p).ok()?;
                if m.is_dir() {
                    stack.push(p);
                } else {
                    total = total.checked_add(m.len())?;
                }
            }
        }
        return Some(total);
    }
    None
}

#[tauri::command]
async fn file_sizes(paths: Vec<String>) -> Result<Vec<Option<u64>>, String> {
    tokio::task::spawn_blocking(move || {
        paths.iter().map(|p| path_size(Path::new(p))).collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// (names, total bytes) for a send's History entry. Sizes come from
/// `path_size` (recursive for directories); unknown sizes count 0.
fn send_history_files(files: &[String]) -> (Vec<String>, u64) {
    let names = files
        .iter()
        .map(|f| {
            Path::new(f)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(f.as_str())
                .to_string()
        })
        .collect::<Vec<String>>();
    let total = files
        .iter()
        .filter_map(|f| path_size(Path::new(f)))
        .sum();
    (names, total)
}

/// Existing files named on the startup command line (the Explorer
/// "Send with EasyTransfer" verb passes the target as argv %1).
/// Non-file args (flags, nonexistent paths, directories) are dropped.
/// On Windows a relaunch while an instance is already running forwards
/// these paths to that instance over a named pipe and exits (see the
/// single-instance launch forwarding below).
fn startup_file_args() -> Vec<String> {
    std::env::args()
        .skip(1)
        .filter(|arg| Path::new(arg).is_file())
        .collect()
}

/// Drain the startup file args captured in `main` (before the builder
/// runs, so the frontend's first invoke already sees them). A second
/// call returns an empty list. Normal launches (no args) store nothing.
#[tauri::command]
fn take_pending_files(state: State<'_, AppState>) -> Vec<String> {
    std::mem::take(&mut *lock(&state.shared().pending_files))
}

/// Default receive folder for press-only mode: `<Downloads>\EasyTransfer`,
/// created on demand. The GUI starts receiving there on launch so a child
/// never has to pick a folder first (changing it stays in Advanced tools).
#[tauri::command]
fn default_receive_dir() -> Result<String, String> {
    let home = std::env::var_os("USERPROFILE")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| "could not find your user folder".to_string())?;
    let dir = home.join("Downloads").join("EasyTransfer");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.to_string_lossy().into_owned())
}

/// Open a folder in the OS file manager (the GUI's "Done → Open" button).
/// Windows-only build today; other platforms get a clear error.
#[tauri::command]
fn open_folder(path: String) -> Result<(), String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("no folder chosen".into());
    }
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("opening folders is only supported on Windows".into())
    }
}

// ---------- single-instance launch forwarding (Windows named pipe) ----------
//
// Fixed pipe `\\.\pipe\easytransfer-launch`, newline-separated UTF-8 paths,
// one connection per launch, then close. The first instance creates the
// pipe with FILE_FLAG_FIRST_PIPE_INSTANCE: a second creator then fails
// deterministically with ERROR_ACCESS_DENIED and acts as a client instead
// of opening a second window. (Max instances must exceed 1 for that:
// verified empirically, with a limit of 1 the instance-busy check wins
// and the second creator gets ERROR_PIPE_BUSY instead — that code is
// also accepted below as an already-running signal, defensively.)
// The first instance serves the pipe on a
// dedicated thread: blocking ConnectNamedPipe + read-to-EOF per connection,
// received existing-file paths are appended to `pending_files` (the same
// queue the mount-time drain reads) and emitted as `pending-files` for the
// already-mounted frontend. Any failure is logged and merely falls back to
// a normal launch (today's second-window behaviour); it must never block
// or crash startup. Raw kernel32 FFI is used, so no new dependency (`std`
// has no named-pipe API and the `windows` crate at 0.62.2 is only a
// transitive dep in Cargo.lock).
#[cfg(windows)]
mod launch_pipe {
    use super::*;
    use std::ffi::c_void;

    const PIPE_NAME: &str = r"\\.\pipe\easytransfer-launch";

    const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
    const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;
    const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
    const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
    const PIPE_WAIT: u32 = 0x0000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const OPEN_EXISTING: u32 = 3;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
    const PIPE_UNLIMITED_INSTANCES: u32 = 255;
    const ERROR_FILE_NOT_FOUND: u32 = 2;
    const ERROR_ACCESS_DENIED: u32 = 5;
    const ERROR_PIPE_CONNECTED: u32 = 535;
    const ERROR_PIPE_BUSY: u32 = 231;
    const MAX_LAUNCH_PAYLOAD: usize = 1024 * 1024;

    type Handle = *mut c_void;
    const INVALID_HANDLE_VALUE: Handle = -1_isize as *mut c_void;

    #[allow(non_snake_case)]
    extern "system" {
        fn CreateNamedPipeW(
            lp_name: *const u16,
            dw_open_mode: u32,
            dw_pipe_mode: u32,
            n_max_instances: u32,
            n_out_buffer_size: u32,
            n_in_buffer_size: u32,
            n_default_time_out: u32,
            lp_security_attributes: *mut c_void,
        ) -> Handle;
        fn ConnectNamedPipe(pipe: Handle, lp_overlapped: *mut c_void) -> i32;
        fn DisconnectNamedPipe(pipe: Handle) -> i32;
        fn ReadFile(
            handle: Handle,
            buffer: *mut u8,
            number_of_bytes_to_read: u32,
            number_of_bytes_read: *mut u32,
            lp_overlapped: *mut c_void,
        ) -> i32;
        fn WriteFile(
            handle: Handle,
            buffer: *const u8,
            number_of_bytes_to_write: u32,
            number_of_bytes_written: *mut u32,
            lp_overlapped: *mut c_void,
        ) -> i32;
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: u32,
            dw_share_mode: u32,
            lp_security_attributes: *mut c_void,
            dw_creation_disposition: u32,
            dw_flags_and_attributes: u32,
            h_template_file: Handle,
        ) -> Handle;
        fn WaitNamedPipeW(lp_named_pipe_name: *const u16, n_time_out: u32) -> i32;
        fn FlushFileBuffers(handle: Handle) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
        fn GetLastError() -> u32;
    }

    fn pipe_name_w() -> Vec<u16> {
        PIPE_NAME.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Write `files` (one path per line) to the running instance. Bounded
    /// retries (~5 s worst case, normally instant); false on any failure.
    fn forward_to_running_instance(name_w: &[u16], files: &[String]) -> bool {
        let mut payload = Vec::new();
        for f in files {
            payload.extend_from_slice(f.as_bytes());
            payload.push(b'\n');
        }
        for _attempt in 0..5 {
            // Wait until a pipe instance is available (the server thread
            // may be finishing a previous connection), then open it.
            if unsafe { WaitNamedPipeW(name_w.as_ptr(), 1000) } == 0 {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            let handle = unsafe {
                CreateFileW(
                    name_w.as_ptr(),
                    GENERIC_WRITE,
                    0,
                    std::ptr::null_mut(),
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    std::ptr::null_mut(),
                )
            };
            if handle == INVALID_HANDLE_VALUE || handle.is_null() {
                let err = unsafe { GetLastError() };
                if err == ERROR_PIPE_BUSY || err == ERROR_FILE_NOT_FOUND {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                eprintln!("[easy-transfer] launch pipe open failed ({err})");
                return false;
            }
            let mut ok = true;
            let mut offset = 0usize;
            while offset < payload.len() {
                let mut written: u32 = 0;
                let chunk = &payload[offset..];
                let write_ok = unsafe {
                    WriteFile(
                        handle,
                        chunk.as_ptr(),
                        chunk.len().min(u32::MAX as usize) as u32,
                        &mut written,
                        std::ptr::null_mut(),
                    )
                };
                if write_ok == 0 || written == 0 {
                    let err = unsafe { GetLastError() };
                    eprintln!("[easy-transfer] launch pipe write failed ({err})");
                    ok = false;
                    break;
                }
                offset += written as usize;
            }
            if ok {
                // Best effort: the bytes are already handed to the pipe.
                let _ = unsafe { FlushFileBuffers(handle) };
            }
            unsafe {
                CloseHandle(handle);
            }
            return ok;
        }
        eprintln!("[easy-transfer] launch pipe not available after retries");
        false
    }

    /// Try to become the first instance. On success returns the server
    /// pipe handle (as `usize` for transport across the cfg boundary).
    /// If another instance is already running, forwards `files` to it and
    /// exits the process on success; on any other failure returns `None`
    /// so startup continues as a normal (second-window) launch.
    pub fn first_instance(files: &[String]) -> Option<usize> {
        let name_w = pipe_name_w();
        let handle = unsafe {
            CreateNamedPipeW(
                name_w.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                // >1 so a second creator deterministically fails with
                // ERROR_ACCESS_DENIED (FILE_FLAG_FIRST_PIPE_INSTANCE)
                // rather than ERROR_PIPE_BUSY from the instance limit;
                // the server thread only ever creates this one instance.
                PIPE_UNLIMITED_INSTANCES,
                64 * 1024,
                64 * 1024,
                0,
                std::ptr::null_mut(),
            )
        };
        if handle != INVALID_HANDLE_VALUE && !handle.is_null() {
            return Some(handle as usize);
        }
        let err = unsafe { GetLastError() };
        if err != ERROR_ACCESS_DENIED && err != ERROR_PIPE_BUSY {
            eprintln!(
                "[easy-transfer] launch pipe create failed ({err}); \
                 continuing without single-instance forwarding"
            );
            return None;
        }
        // ERROR_ACCESS_DENIED under FILE_FLAG_FIRST_PIPE_INSTANCE means a
        // live instance already owns the pipe: act as a client, then exit.
        // (ERROR_PIPE_BUSY is accepted too: should the instance-limit
        // check ever win on some Windows version, a busy pipe still means
        // a live owner; if forwarding then fails we fall back below.)
        eprintln!(
            "[easy-transfer] another instance is already running; \
             forwarding {} file(s) to it and exiting",
            files.len()
        );
        if forward_to_running_instance(&name_w, files) {
            std::process::exit(0);
        }
        eprintln!("[easy-transfer] launch forwarding failed; continuing with normal launch");
        None
    }

    /// Dedicated server thread: reuse the single pipe instance across
    /// connections (blocking ConnectNamedPipe, read to EOF, disconnect).
    /// Received existing-file paths go to `pending_files` first (so a
    /// not-yet-mounted frontend still drains them on mount), then are
    /// emitted as `pending-files` if the app handle is already available.
    pub fn spawn_server(
        handle: usize,
        shared: Arc<SharedState>,
        app_slot: Arc<Mutex<Option<tauri::AppHandle>>>,
    ) {
        std::thread::spawn(move || {
            // SAFETY: `handle` is the CreateNamedPipeW handle created in
            // `first_instance` on this same call path; it is only used
            // here, on this one thread, until closed at the end.
            unsafe {
                let pipe = handle as Handle;
                loop {
                    if ConnectNamedPipe(pipe, std::ptr::null_mut()) == 0 {
                        let err = GetLastError();
                        if err != ERROR_PIPE_CONNECTED {
                            eprintln!("[easy-transfer] launch pipe ConnectNamedPipe failed ({err})");
                            break;
                        }
                        // ERROR_PIPE_CONNECTED: client already connected.
                    }
                    let mut data: Vec<u8> = Vec::new();
                    let mut buf = [0u8; 4096];
                    loop {
                        let mut read: u32 = 0;
                        if ReadFile(
                            pipe,
                            buf.as_mut_ptr(),
                            buf.len() as u32,
                            &mut read,
                            std::ptr::null_mut(),
                        ) == 0
                            || read == 0
                        {
                            break; // EOF / broken pipe: client closed.
                        }
                        data.extend_from_slice(&buf[..read as usize]);
                        if data.len() > MAX_LAUNCH_PAYLOAD {
                            eprintln!("[easy-transfer] launch pipe payload too large; dropping");
                            break;
                        }
                    }
                    let text = String::from_utf8_lossy(&data);
                    // `lines()` strips `\n` and any trailing `\r`; do not
                    // trim other whitespace: paths may contain spaces.
                    let paths: Vec<String> = text
                        .lines()
                        .filter(|line| !line.is_empty() && Path::new(line).is_file())
                        .map(|line| line.to_string())
                        .collect();
                    if !paths.is_empty() {
                        lock(&shared.pending_files).extend(paths.iter().cloned());
                        if let Some(app) = lock(&app_slot).clone() {
                            let _ = app.emit("pending-files", paths.clone());
                        }
                    }
                    DisconnectNamedPipe(pipe);
                }
                CloseHandle(pipe);
            }
        });
    }
}

#[cfg(windows)]
fn launch_pipe_first_instance(files: &[String]) -> Option<usize> {
    launch_pipe::first_instance(files)
}

#[cfg(not(windows))]
fn launch_pipe_first_instance(_files: &[String]) -> Option<usize> {
    None
}

#[cfg(windows)]
fn spawn_launch_pipe_server(
    handle: usize,
    shared: Arc<SharedState>,
    app_slot: Arc<Mutex<Option<tauri::AppHandle>>>,
) {
    launch_pipe::spawn_server(handle, shared, app_slot)
}

#[cfg(not(windows))]
fn spawn_launch_pipe_server(
    _handle: usize,
    _shared: Arc<SharedState>,
    _app_slot: Arc<Mutex<Option<tauri::AppHandle>>>,
) {
}

fn validate_peer(peer: &str) -> Result<(), String> {
    let peer = peer.trim();
    if peer.is_empty() {
        return Err("empty peer address (expected ip:port)".into());
    }
    let Some((host, port)) = peer.rsplit_once(':') else {
        return Err(format!("invalid peer {peer:?} (expected ip:port)"));
    };
    if host.trim().is_empty() {
        return Err(format!("invalid peer {peer:?} (expected ip:port)"));
    }
    port.parse::<u16>()
        .ok()
        .filter(|p| *p != 0)
        .ok_or_else(|| format!("invalid peer port in {peer:?} (expected ip:port)"))?;
    Ok(())
}

// ---------- WAN (internet) pairing helpers ----------

#[derive(Debug, Clone, Serialize)]
struct WanRoomSecret {
    room_hex: String,
    secret_hex: String,
}

#[derive(Debug, Clone, Serialize)]
struct WanTyped {
    digits: String,
    phrase: String,
    room_hex: String,
    secret_hex: String,
}

fn to_hex(bytes: &[u8]) -> String {
    transfer_core::transfer::room_id_hex(bytes)
}

/// Decode a user-supplied hex string (whitespace-tolerant, optional
/// `0x` prefix) to raw bytes. Empty / odd-length / non-hex => Err.
fn decode_hex(value: &str, label: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = value.chars().filter(|c| !c.is_whitespace()).collect();
    let cleaned = cleaned
        .strip_prefix("0x")
        .or_else(|| cleaned.strip_prefix("0X"))
        .unwrap_or(&cleaned);
    if cleaned.is_empty() {
        return Err(format!("empty {label} hex"));
    }
    if cleaned.len() % 2 != 0 {
        return Err(format!("invalid {label} hex: odd length"));
    }
    let mut out = Vec::with_capacity(cleaned.len() / 2);
    let bytes = cleaned.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let pair = std::str::from_utf8(&bytes[i..i + 2])
            .map_err(|_| format!("invalid {label} hex"))?;
        let byte = u8::from_str_radix(pair, 16)
            .map_err(|_| format!("invalid {label} hex: {pair:?}"))?;
        out.push(byte);
        i += 2;
    }
    Ok(out)
}

/// Standard-alphabet base64 (with padding), matching the engine's
/// `STANDARD.encode(pubkey)` for the QR v2 `pk` field. Implemented
/// inline because base64 is not a direct dependency of this shell.
fn b64_encode_std(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[((n >> 18) & 63) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[tauri::command]
async fn start_send(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    peer: String,
    files: Vec<String>,
    alias: String,
    expected_fingerprint: Option<String>,
    peer_label: Option<String>,
) -> Result<String, String> {
    if files.is_empty() {
        return Err("no files to send".into());
    }
    if files.iter().any(|f| f.trim().is_empty()) {
        return Err("empty file path in selection".into());
    }
    validate_peer(&peer)?;
    let peer = peer.trim().to_string();

    let shared = state.shared();
    let identity = identity(&shared)?;
    let id = next_id(&shared, "send");
    let cancel = new_cancel_token();
    lock(&shared.transfers).insert(id.clone(), cancel.clone());

    let paths: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
    let files_total = Arc::new(Mutex::new(files.len() as u64));
    let hist_peer = peer_label
        .as_deref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| peer.clone());
    let reporter = Arc::new(Reporter::new(
        app.clone(),
        id.clone(),
        "send".to_string(),
        files_total,
        shared.clone(),
        hist_peer.clone(),
        String::new(),
    ));
    let (hist_names, hist_bytes) = send_history_files(&files);
    reporter.set_history(&hist_peer, hist_names, hist_bytes);
    let progress = make_progress_callback(reporter.clone());

    reporter.emit_started(&format!("sending {} file(s) to {peer}", paths.len()));
    emit_log(
        &app,
        format!("[easy-transfer] sending {} file(s) to {peer}", paths.len()),
    );

    let task_app = app;
    let task_shared = shared;
    let task_id = id.clone();
    let task_cancel = cancel;
    let _ = tauri::async_runtime::spawn(async move {
        let result = transfer_core::transfer::send_files_with(
            &paths,
            &peer,
            &identity,
            expected_fingerprint.as_deref(),
            CHUNK_SIZE,
            &task_cancel,
            &progress,
            &alias,
        )
        .await;
        match result {
            Ok(stats) => {
                let message = format!(
                    "sent {} bytes in {} chunks ({} skipped via resume)",
                    stats.bytes_sent, stats.chunks_sent, stats.chunks_skipped_resume
                );
                reporter.finish(true, message.clone());
                emit_log(&task_app, format!("[easy-transfer] {message}"));
            }
            Err(e) => {
                let message = format!("{e:#}");
                reporter.finish(false, message.clone());
                emit_log(&task_app, format!("[easy-transfer] send failed: {message}"));
            }
        }
        lock(&task_shared.transfers).remove(&task_id);
    });
    Ok(id)
}

#[tauri::command]
async fn cancel_transfer(state: State<'_, AppState>, id: String) -> Result<(), String> {
    cancel_by_id(&state.shared(), &id)
}

#[tauri::command]
async fn start_serve(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    dir: String,
    port: u16,
    alias: String,
) -> Result<String, String> {
    if dir.trim().is_empty() {
        return Err("empty save directory".into());
    }
    if port == 0 {
        return Err("port must be non-zero".into());
    }
    // Fail fast if the port is taken; the serve loop rebinds per transfer.
    {
        let _listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
            .await
            .map_err(|e| format!("cannot listen on port {port}: {e}"))?;
    }

    let alias = alias.trim().to_string();
    let identity = identity(&state.shared())?;
    let fingerprint = identity.fingerprint().to_string();
    let device_id = identity.device_id();

    let shared = state.shared();
    let id = next_id(&shared, "serve");
    let cancel = new_cancel_token();
    lock(&shared.transfers).insert(id.clone(), cancel.clone());

    let payload = QrPayload {
        v: 1,
        name: alias.clone(),
        ip: local_ipv4(),
        port,
        fp: fingerprint.clone(),
        did: device_id,
        pk: None,
    };
    let qr = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    let response = serde_json::json!({ "id": id.clone(), "qr": qr }).to_string();

    // LAN discovery alongside the receiver (mirrors CLI `serve`).
    let discovery_cancel = cancel.clone();
    let discovery_app = app.clone();
    let discovery_alias = alias.clone();
    let discovery_fingerprint = fingerprint.clone();
    let _ = tauri::async_runtime::spawn(async move {
        let result = transfer_core::discovery::discovery_loop(
            discovery_alias,
            discovery_fingerprint,
            "desktop".to_string(),
            &discovery_cancel,
            &None,
        )
        .await;
        if let Err(e) = result {
            if !discovery_cancel.load(Ordering::SeqCst) {
                emit_log(
                    &discovery_app,
                    format!("[easy-transfer] discovery ended: {e:#}"),
                );
            }
        }
    });

    // Receive loop: one gated transfer per iteration until cancelled.
    let dir_path = PathBuf::from(dir.trim());
    let task_identity = identity;
    let task_app = app;
    let task_shared = shared;
    let task_id = id.clone();
    let task_cancel = cancel;
    let _ = tauri::async_runtime::spawn(async move {
        emit_log(
            &task_app,
            format!(
                "[easy-transfer] listening on 0.0.0.0:{port}  save-dir={}",
                dir_path.display()
            ),
        );
        let mut consecutive_failures: u32 = 0;
        while !task_cancel.load(Ordering::SeqCst) {
            let files_total = Arc::new(Mutex::new(0u64));
            let reporter = Arc::new(Reporter::new(
                task_app.clone(),
                task_id.clone(),
                "receive".to_string(),
                files_total.clone(),
                task_shared.clone(),
                String::new(),
                dir_path.display().to_string(),
            ));
            let progress = make_progress_callback(reporter.clone());
            let prepare = make_prepare_callback(
                task_app.clone(),
                task_shared.clone(),
                files_total.clone(),
                Some(reporter.clone()),
            );
            let result = transfer_core::transfer::serve_once_with(
                dir_path.clone(),
                port,
                &task_identity,
                &task_cancel,
                &progress,
                &prepare,
            )
            .await;
            let had_activity = *lock(&files_total) > 0 || reporter.has_snapshot();
            let cancelled = task_cancel.load(Ordering::SeqCst);
            let mut backoff = false;
            match result {
                Ok(()) => {
                    consecutive_failures = 0;
                    reporter.finish(true, "transfer complete".to_string());
                    emit_log(&task_app, "[easy-transfer] transfer complete");
                }
                Err(e) => {
                    let message = format!("{e:#}");
                    if cancelled {
                        if had_activity {
                            reporter.finish(false, message.clone());
                            emit_log(
                                &task_app,
                                format!("[easy-transfer] transfer interrupted: {message}"),
                            );
                        }
                        break;
                    }
                    if had_activity {
                        consecutive_failures = 0;
                        reporter.finish(false, message.clone());
                        emit_log(
                            &task_app,
                            format!(
                                "[easy-transfer] transfer interrupted: {message} (resume by re-running send)"
                            ),
                        );
                    } else {
                        consecutive_failures += 1;
                        emit_log(
                            &task_app,
                            format!("[easy-transfer] serve-once failed: {message}"),
                        );
                        if consecutive_failures >= 3 {
                            emit_log(
                                &task_app,
                                "[easy-transfer] serve loop giving up after repeated failures",
                            );
                            break;
                        }
                        backoff = true;
                    }
                }
            }
            if !cancelled {
                tokio::time::sleep(if backoff {
                    Duration::from_secs(1)
                } else {
                    Duration::from_millis(200)
                })
                .await;
            }
        }
        lock(&task_shared.transfers).remove(&task_id);
        emit_log(&task_app, "[easy-transfer] serve stopped");
    });
    Ok(response)
}

#[tauri::command]
async fn stop_serve(state: State<'_, AppState>, id: String) -> Result<(), String> {
    cancel_by_id(&state.shared(), &id)
}

// ---------- Windows Mobile Hotspot commands ----------
//
// One-click "Hotspot direct": drive Windows Mobile Hotspot through the
// WinRT NetworkOperatorTetheringManager instead of sending the user to
// Settings. Spike-verified 2026-12-13 from an unpackaged Rust binary
// (experiments/hotspot-spike): manager creation, SSID/passphrase read,
// 5 GHz band configure and start/stop all succeed; state On=1/Off=2,
// operation Success=0/AlreadyOn=9. The phone then joins this hotspot
// and the existing LAN discovery/send path runs unchanged over the
// hotspot subnet (typically 192.168.137.0/24).

#[derive(Debug, Clone, Serialize)]
struct HotspotStatus {
    state: String,
    ssid: String,
    passphrase: String,
    band: String,
    five_ghz_supported: bool,
    client_count: u32,
}

#[cfg(windows)]
mod hotspot {
    use super::HotspotStatus;
    use windows::Networking::Connectivity::{ConnectionProfile, NetworkInformation};
    use windows::Networking::NetworkOperators::{
        NetworkOperatorTetheringManager, TetheringOperationalState, TetheringWiFiBand,
    };
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    fn ensure_com() {
        // Best-effort MTA init on the calling (command) thread. S_FALSE /
        // RPC_E_CHANGED_MODE on re-init or a pre-initialized apartment are
        // fine: the WinRT calls below are apartment-agnostic once COM is up.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    }

    fn err_str(what: &str, e: &windows::core::Error) -> String {
        format!("{what}: {e}")
    }

    fn manager() -> Result<NetworkOperatorTetheringManager, String> {
        ensure_com();
        // Prefer the internet connection profile (the uplink the hotspot
        // shares); fall back to the first connection profile so a hotspot
        // can still start on a machine whose uplink has no internet route
        // (LAN-only transfer does not need one).
        let profile: ConnectionProfile =
            match NetworkInformation::GetInternetConnectionProfile() {
                Ok(p) => p,
                Err(_) => {
                    let profiles = NetworkInformation::GetConnectionProfiles()
                        .map_err(|e| err_str("hotspot profiles read failed", &e))?;
                    let iter = profiles
                        .First()
                        .map_err(|e| err_str("hotspot profiles read failed", &e))?;
                    let advanced = iter
                        .MoveNext()
                        .map_err(|e| err_str("hotspot profiles read failed", &e))?;
                    if !advanced {
                        return Err("no network connection profile for hotspot".into());
                    }
                    iter.Current()
                        .map_err(|e| err_str("hotspot profile read failed", &e))?
                }
            };
        NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile)
            .map_err(|e| err_str("hotspot manager creation failed", &e))
    }

    fn band_name(band: i32) -> &'static str {
        match band {
            0 => "auto",
            1 => "2.4 GHz",
            2 => "5 GHz",
            3 => "6 GHz",
            _ => "unknown",
        }
    }

    fn status_of(m: &NetworkOperatorTetheringManager) -> Result<HotspotStatus, String> {
        let state = match m.TetheringOperationalState() {
            Ok(TetheringOperationalState::On) => "on",
            Ok(TetheringOperationalState::Off) => "off",
            Ok(TetheringOperationalState::InTransition) => "transition",
            _ => "unknown",
        }
        .to_string();
        let cfg = m
            .GetCurrentAccessPointConfiguration()
            .map_err(|e| err_str("hotspot config read failed", &e))?;
        let ssid = cfg
            .Ssid()
            .map(|s| s.to_string())
            .map_err(|e| err_str("hotspot SSID read failed", &e))?;
        let passphrase = cfg
            .Passphrase()
            .map(|s| s.to_string())
            .map_err(|e| err_str("hotspot passphrase read failed", &e))?;
        let band = cfg.Band().map(|b| b.0).unwrap_or(-1);
        let five_ghz_supported = cfg
            .IsBandSupported(TetheringWiFiBand::FiveGigahertz)
            .unwrap_or(false);
        Ok(HotspotStatus {
            state,
            ssid,
            passphrase,
            band: band_name(band).to_string(),
            five_ghz_supported,
            client_count: m.ClientCount().unwrap_or(0),
        })
    }

    fn operation_error(what: &str, status: i32, extra: String) -> String {
        let name = match status {
            0 => "Success",
            1 => "Unknown",
            2 => "MobileBroadbandDeviceOff",
            3 => "WiFiDeviceOff",
            4 => "EntitlementCheckTimeout",
            5 => "EntitlementCheckFailure",
            6 => "OperationInProgress",
            7 => "BluetoothDeviceOff",
            8 => "NetworkLimitedConnectivity",
            9 => "AlreadyOn",
            10 => "RadioRestriction",
            11 => "BandInterference",
            _ => "Other",
        };
        if extra.is_empty() {
            format!("{what} failed: {name} ({status})")
        } else {
            format!("{what} failed: {name} ({status}): {extra}")
        }
    }

    // WinRT/COM objects are !Send, so the async work runs on a
    // per-call current-thread runtime inside `spawn_blocking` (the
    // same shape the spike used); the Tauri command futures only ever
    // hold owned, Send results.
    fn run_current_thread<F, Fut>(f: F) -> Result<HotspotStatus, String>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<HotspotStatus, String>>,
    {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("hotspot runtime init failed: {e}"))?;
        rt.block_on(f())
    }

    pub fn status_blocking() -> Result<HotspotStatus, String> {
        let m = manager()?;
        status_of(&m)
    }

    pub fn start_blocking() -> Result<HotspotStatus, String> {
        run_current_thread(start_async)
    }

    pub fn stop_blocking() -> Result<HotspotStatus, String> {
        run_current_thread(stop_async)
    }

    async fn start_async() -> Result<HotspotStatus, String> {
        let m = manager()?;
        // Prefer 5 GHz when the band is still Auto: single-hop, wide
        // channel, far faster than 2.4 GHz for a room-scale transfer.
        // Best-effort: a configure failure must not block starting.
        if let Ok(cfg) = m.GetCurrentAccessPointConfiguration() {
            let band_now = cfg.Band().map(|b| b.0).unwrap_or(-1);
            if band_now == 0
                && cfg
                    .IsBandSupported(TetheringWiFiBand::FiveGigahertz)
                    .unwrap_or(false)
            {
                if cfg.SetBand(TetheringWiFiBand::FiveGigahertz).is_ok() {
                    if let Ok(op) = m.ConfigureAccessPointAsync(&cfg) {
                        let _ = op.await;
                    }
                }
            }
        }
        let op = m
            .StartTetheringAsync()
            .map_err(|e| err_str("hotspot start failed", &e))?;
        let result = op
            .await
            .map_err(|e| err_str("hotspot start failed", &e))?;
        check_result("hotspot start", &result)?;
        status_of(&m)
    }

    async fn stop_async() -> Result<HotspotStatus, String> {
        let m = manager()?;
        let op = m
            .StopTetheringAsync()
            .map_err(|e| err_str("hotspot stop failed", &e))?;
        let result = op
            .await
            .map_err(|e| err_str("hotspot stop failed", &e))?;
        check_result("hotspot stop", &result)?;
        status_of(&m)
    }

    fn check_result(
        what: &str,
        result: &windows::Networking::NetworkOperators::NetworkOperatorTetheringOperationResult,
    ) -> Result<(), String> {
        let status = result.Status().map(|s| s.0).unwrap_or(-1);
        // 0 = Success, 9 = AlreadyOn: both satisfy the caller's intent
        // (on for start, off/idempotent for stop).
        if status == 0 || status == 9 {
            return Ok(());
        }
        let extra = result
            .AdditionalErrorMessage()
            .map(|s| s.to_string())
            .unwrap_or_default();
        Err(operation_error(what, status, extra))
    }
}

#[cfg(windows)]
use hotspot::{start_blocking as hotspot_start_impl, status_blocking as hotspot_status_impl, stop_blocking as hotspot_stop_impl};

#[cfg(not(windows))]
fn hotspot_status_impl() -> Result<HotspotStatus, String> {
    Err("hotspot control is Windows-only".into())
}

#[cfg(not(windows))]
fn hotspot_start_impl() -> Result<HotspotStatus, String> {
    Err("hotspot control is Windows-only".into())
}

#[cfg(not(windows))]
fn hotspot_stop_impl() -> Result<HotspotStatus, String> {
    Err("hotspot control is Windows-only".into())
}

async fn hotspot_via_blocking(
    f: fn() -> Result<HotspotStatus, String>,
) -> Result<HotspotStatus, String> {
    tokio::task::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn hotspot_status() -> Result<HotspotStatus, String> {
    hotspot_via_blocking(hotspot_status_impl).await
}

#[tauri::command]
async fn hotspot_start(app: tauri::AppHandle) -> Result<HotspotStatus, String> {
    let status = hotspot_via_blocking(hotspot_start_impl).await?;
    emit_log(
        &app,
        format!(
            "[easy-transfer] hotspot on: {} ({}, {} client(s))",
            status.ssid, status.band, status.client_count
        ),
    );
    Ok(status)
}

#[tauri::command]
async fn hotspot_stop(app: tauri::AppHandle) -> Result<HotspotStatus, String> {
    let status = hotspot_via_blocking(hotspot_stop_impl).await?;
    emit_log(&app, "[easy-transfer] hotspot off");
    Ok(status)
}

// ---------- WAN (internet) commands ----------

#[tauri::command]
fn wan_new_room_secret() -> Result<WanRoomSecret, String> {
    let (room, secret) = transfer_core::transfer::new_room_secret();
    Ok(WanRoomSecret {
        room_hex: transfer_core::transfer::room_id_hex(&room),
        secret_hex: to_hex(&secret),
    })
}

#[tauri::command]
fn wan_generate_typed() -> Result<WanTyped, String> {
    let pair = wordlist::generate_typed_pairing();
    Ok(WanTyped {
        digits: pair.digits.clone(),
        phrase: pair.phrase.clone(),
        room_hex: wordlist::typed_room_hex(&pair.digits),
        secret_hex: wordlist::typed_secret_hex(&pair.phrase),
    })
}

#[tauri::command]
fn wan_device_public_key_b64(state: State<'_, AppState>) -> Result<String, String> {
    let identity = identity(&state.shared())?;
    Ok(b64_encode_std(&identity.public_key_bytes()))
}

#[tauri::command]
fn wan_typed_room_hex(digits: String) -> String {
    wordlist::typed_room_hex(&digits)
}

#[tauri::command]
fn wan_typed_secret_hex(phrase: String) -> String {
    wordlist::typed_secret_hex(&phrase)
}

#[tauri::command]
async fn start_wan_receive(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    dir: String,
    signaling_url: String,
    room_id_hex: String,
    secret_hex: String,
    alias: String,
) -> Result<String, String> {
    if dir.trim().is_empty() {
        return Err("empty save directory".into());
    }
    let signaling_url = signaling_url.trim().to_string();
    if signaling_url.is_empty() {
        return Err("empty signaling URL".into());
    }
    let room = decode_hex(&room_id_hex, "room")?;
    let secret = decode_hex(&secret_hex, "secret")?;
    let alias = {
        let a = alias.trim().to_string();
        if a.is_empty() {
            "desktop".to_string()
        } else {
            a
        }
    };
    let identity = identity(&state.shared())?;

    let shared = state.shared();
    let id = next_id(&shared, "wan-serve");
    let cancel = new_cancel_token();
    lock(&shared.transfers).insert(id.clone(), cancel.clone());

    let dir_path = PathBuf::from(dir.trim());
    let task_app = app;
    let task_shared = shared;
    let task_id = id.clone();
    let task_cancel = cancel;
    // Receive loop: one gated WAN transfer per iteration until
    // cancelled, retrying 250 ms after any error (mirrors the LAN
    // serve loop's logging / reporter handling).
    let _ = tauri::async_runtime::spawn(async move {
        emit_log(
            &task_app,
            format!(
                "[easy-transfer] WAN listening room {} signaling {} save-dir={}",
                to_hex(&room),
                signaling_url,
                dir_path.display()
            ),
        );
        while !task_cancel.load(Ordering::SeqCst) {
            let files_total = Arc::new(Mutex::new(0u64));
            let reporter = Arc::new(Reporter::new(
                task_app.clone(),
                task_id.clone(),
                "receive".to_string(),
                files_total.clone(),
                task_shared.clone(),
                String::new(),
                dir_path.display().to_string(),
            ));
            let progress = make_progress_callback(reporter.clone());
            let prepare = make_prepare_callback(
                task_app.clone(),
                task_shared.clone(),
                files_total.clone(),
                Some(reporter.clone()),
            );
            let result = transfer_core::transfer::serve_wan_once(
                dir_path.clone(),
                &signaling_url,
                &room,
                &secret,
                &identity,
                "desktop",
                &alias,
                &task_cancel,
                &progress,
                &prepare,
            )
            .await;
            let had_activity = *lock(&files_total) > 0 || reporter.has_snapshot();
            let cancelled = task_cancel.load(Ordering::SeqCst);
            match result {
                Ok(()) => {
                    reporter.finish(true, "transfer complete".to_string());
                    emit_log(&task_app, "[easy-transfer] WAN transfer complete");
                }
                Err(e) => {
                    let message = format!("{e:#}");
                    if cancelled {
                        if had_activity {
                            reporter.finish(false, message.clone());
                            emit_log(
                                &task_app,
                                format!("[easy-transfer] WAN transfer interrupted: {message}"),
                            );
                        }
                        break;
                    }
                    if had_activity {
                        reporter.finish(false, message.clone());
                        emit_log(
                            &task_app,
                            format!(
                                "[easy-transfer] WAN transfer interrupted: {message} (resume by re-running send)"
                            ),
                        );
                    } else {
                        emit_log(
                            &task_app,
                            format!("[easy-transfer] WAN serve-once failed: {message}"),
                        );
                    }
                }
            }
            if !cancelled {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
        lock(&task_shared.transfers).remove(&task_id);
        emit_log(&task_app, "[easy-transfer] WAN serve stopped");
    });
    Ok(id)
}

#[tauri::command]
async fn start_wan_send(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    signaling_url: String,
    room_id_hex: String,
    secret_hex: String,
    files: Vec<String>,
    alias: String,
    expected_fingerprint: Option<String>,
) -> Result<String, String> {
    if files.is_empty() {
        return Err("no files to send".into());
    }
    if files.iter().any(|f| f.trim().is_empty()) {
        return Err("empty file path in selection".into());
    }
    let signaling_url = signaling_url.trim().to_string();
    if signaling_url.is_empty() {
        return Err("empty signaling URL".into());
    }
    let room = decode_hex(&room_id_hex, "room")?;
    let secret = decode_hex(&secret_hex, "secret")?;
    let alias = {
        let a = alias.trim().to_string();
        if a.is_empty() {
            "desktop".to_string()
        } else {
            a
        }
    };
    let expected_fingerprint = expected_fingerprint
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let shared = state.shared();
    let identity = identity(&shared)?;
    let id = next_id(&shared, "wan-send");
    let cancel = new_cancel_token();
    lock(&shared.transfers).insert(id.clone(), cancel.clone());

    let paths: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
    let files_total = Arc::new(Mutex::new(files.len() as u64));
    let reporter = Arc::new(Reporter::new(
        app.clone(),
        id.clone(),
        "send".to_string(),
        files_total,
        shared.clone(),
        "Far away device".to_string(),
        String::new(),
    ));
    let (hist_names, hist_bytes) = send_history_files(&files);
    reporter.set_history("Far away device", hist_names, hist_bytes);
    let progress = make_progress_callback(reporter.clone());

    reporter.emit_started(&format!(
        "sending {} file(s) over WAN (room {})",
        paths.len(),
        to_hex(&room)
    ));
    emit_log(
        &app,
        format!(
            "[easy-transfer] sending {} file(s) over WAN (room {})",
            paths.len(),
            to_hex(&room)
        ),
    );

    let task_app = app;
    let task_shared = shared;
    let task_id = id.clone();
    let task_cancel = cancel;
    let _ = tauri::async_runtime::spawn(async move {
        let result = transfer_core::transfer::send_files_wan(
            &paths,
            &signaling_url,
            &room,
            &secret,
            &identity,
            "desktop",
            &alias,
            expected_fingerprint.as_deref(),
            CHUNK_SIZE,
            &task_cancel,
            &progress,
        )
        .await;
        match result {
            Ok(stats) => {
                let message = format!(
                    "sent {} bytes in {} chunks ({} skipped via resume)",
                    stats.bytes_sent, stats.chunks_sent, stats.chunks_skipped_resume
                );
                reporter.finish(true, message.clone());
                emit_log(&task_app, format!("[easy-transfer] {message}"));
            }
            Err(e) => {
                let message = format!("{e:#}");
                reporter.finish(false, message.clone());
                emit_log(
                    &task_app,
                    format!("[easy-transfer] WAN send failed: {message}"),
                );
            }
        }
        lock(&task_shared.transfers).remove(&task_id);
    });
    Ok(id)
}

// ---------- direct (iroh P2P, tunnel fallback) commands ----------
//
// Clone of the WAN commands above, but calling the `direct-iroh`
// entry points (`serve_direct_once` / `send_files_direct`), whose
// signatures are identical to their WAN counterparts. Direct mode
// still pairs over the same signaling URL + room/secret; after PAKE
// the receiver offers its live iroh address over the authenticated
// tunnel and the transfer falls back to that tunnel when a direct
// connection cannot be established.

#[tauri::command]
async fn start_direct_receive(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    dir: String,
    signaling_url: String,
    room_id_hex: String,
    secret_hex: String,
    alias: String,
) -> Result<String, String> {
    if dir.trim().is_empty() {
        return Err("empty save directory".into());
    }
    let signaling_url = signaling_url.trim().to_string();
    if signaling_url.is_empty() {
        return Err("empty signaling URL".into());
    }
    let room = decode_hex(&room_id_hex, "room")?;
    let secret = decode_hex(&secret_hex, "secret")?;
    let alias = {
        let a = alias.trim().to_string();
        if a.is_empty() {
            "desktop".to_string()
        } else {
            a
        }
    };
    let identity = identity(&state.shared())?;

    let shared = state.shared();
    let id = next_id(&shared, "direct-serve");
    let cancel = new_cancel_token();
    lock(&shared.transfers).insert(id.clone(), cancel.clone());

    let dir_path = PathBuf::from(dir.trim());
    let task_app = app;
    let task_shared = shared;
    let task_id = id.clone();
    let task_cancel = cancel;
    // Receive loop: one gated direct transfer per iteration until
    // cancelled, retrying 250 ms after any error (mirrors the WAN
    // serve loop's logging / reporter handling).
    let _ = tauri::async_runtime::spawn(async move {
        emit_log(
            &task_app,
            format!(
                "[easy-transfer] Direct listening room {} signaling {} save-dir={}",
                to_hex(&room),
                signaling_url,
                dir_path.display()
            ),
        );
        while !task_cancel.load(Ordering::SeqCst) {
            let files_total = Arc::new(Mutex::new(0u64));
            let reporter = Arc::new(Reporter::new(
                task_app.clone(),
                task_id.clone(),
                "receive".to_string(),
                files_total.clone(),
                task_shared.clone(),
                String::new(),
                dir_path.display().to_string(),
            ));
            let progress = make_progress_callback(reporter.clone());
            let prepare = make_prepare_callback(
                task_app.clone(),
                task_shared.clone(),
                files_total.clone(),
                Some(reporter.clone()),
            );
            let result = transfer_core::transfer::serve_direct_once(
                dir_path.clone(),
                &signaling_url,
                &room,
                &secret,
                &identity,
                "desktop",
                &alias,
                &task_cancel,
                &progress,
                &prepare,
            )
            .await;
            let had_activity = *lock(&files_total) > 0 || reporter.has_snapshot();
            let cancelled = task_cancel.load(Ordering::SeqCst);
            match result {
                Ok(()) => {
                    reporter.finish(true, "transfer complete".to_string());
                    emit_log(&task_app, "[easy-transfer] Direct transfer complete");
                }
                Err(e) => {
                    let message = format!("{e:#}");
                    if cancelled {
                        if had_activity {
                            reporter.finish(false, message.clone());
                            emit_log(
                                &task_app,
                                format!("[easy-transfer] Direct transfer interrupted: {message}"),
                            );
                        }
                        break;
                    }
                    if had_activity {
                        reporter.finish(false, message.clone());
                        emit_log(
                            &task_app,
                            format!(
                                "[easy-transfer] Direct transfer interrupted: {message} (resume by re-running send)"
                            ),
                        );
                    } else {
                        emit_log(
                            &task_app,
                            format!("[easy-transfer] Direct serve-once failed: {message}"),
                        );
                    }
                }
            }
            if !cancelled {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
        lock(&task_shared.transfers).remove(&task_id);
        emit_log(&task_app, "[easy-transfer] Direct serve stopped");
    });
    Ok(id)
}

#[tauri::command]
async fn start_direct_send(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    signaling_url: String,
    room_id_hex: String,
    secret_hex: String,
    files: Vec<String>,
    alias: String,
    expected_fingerprint: Option<String>,
) -> Result<String, String> {
    if files.is_empty() {
        return Err("no files to send".into());
    }
    if files.iter().any(|f| f.trim().is_empty()) {
        return Err("empty file path in selection".into());
    }
    let signaling_url = signaling_url.trim().to_string();
    if signaling_url.is_empty() {
        return Err("empty signaling URL".into());
    }
    let room = decode_hex(&room_id_hex, "room")?;
    let secret = decode_hex(&secret_hex, "secret")?;
    let alias = {
        let a = alias.trim().to_string();
        if a.is_empty() {
            "desktop".to_string()
        } else {
            a
        }
    };
    let expected_fingerprint = expected_fingerprint
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let shared = state.shared();
    let identity = identity(&shared)?;
    let id = next_id(&shared, "direct-send");
    let cancel = new_cancel_token();
    lock(&shared.transfers).insert(id.clone(), cancel.clone());

    let paths: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
    let files_total = Arc::new(Mutex::new(files.len() as u64));
    let reporter = Arc::new(Reporter::new(
        app.clone(),
        id.clone(),
        "send".to_string(),
        files_total,
        shared.clone(),
        "Far away device".to_string(),
        String::new(),
    ));
    let (hist_names, hist_bytes) = send_history_files(&files);
    reporter.set_history("Far away device", hist_names, hist_bytes);
    let progress = make_progress_callback(reporter.clone());

    reporter.emit_started(&format!(
        "sending {} file(s) over direct (room {})",
        paths.len(),
        to_hex(&room)
    ));
    emit_log(
        &app,
        format!(
            "[easy-transfer] sending {} file(s) over direct (room {})",
            paths.len(),
            to_hex(&room)
        ),
    );

    let task_app = app;
    let task_shared = shared;
    let task_id = id.clone();
    let task_cancel = cancel;
    let _ = tauri::async_runtime::spawn(async move {
        let result = transfer_core::transfer::send_files_direct(
            &paths,
            &signaling_url,
            &room,
            &secret,
            &identity,
            "desktop",
            &alias,
            expected_fingerprint.as_deref(),
            CHUNK_SIZE,
            &task_cancel,
            &progress,
        )
        .await;
        match result {
            Ok(stats) => {
                let message = format!(
                    "sent {} bytes in {} chunks ({} skipped via resume)",
                    stats.bytes_sent, stats.chunks_sent, stats.chunks_skipped_resume
                );
                reporter.finish(true, message.clone());
                emit_log(&task_app, format!("[easy-transfer] {message}"));
            }
            Err(e) => {
                let message = format!("{e:#}");
                reporter.finish(false, message.clone());
                emit_log(
                    &task_app,
                    format!("[easy-transfer] Direct send failed: {message}"),
                );
            }
        }
        lock(&task_shared.transfers).remove(&task_id);
    });
    Ok(id)
}

// ---------- identity ----------

/// This machine's real name (Windows COMPUTERNAME / `hostname`), used
/// as the default device alias so peers see e.g. DESKTOP-LE4H363.
#[tauri::command]
fn machine_name() -> String {
    for var in ["COMPUTERNAME", "HOSTNAME"] {
        if let Ok(value) = std::env::var(var) {
            let value = value.trim();
            if !value.is_empty() {
                return value.to_string();
            }
        }
    }
    if let Ok(output) = std::process::Command::new("hostname").output() {
        let name = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !name.is_empty() {
            return name;
        }
    }
    "desktop".to_string()
}

// ---------- discovery (multicast + mDNS browse/register, subnet sweep) ----------

#[tauri::command]
async fn start_discovery(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    alias: String,
) -> Result<String, String> {
    let alias = alias.trim().to_string();
    let fingerprint = identity(&state.shared())?.fingerprint().to_string();

    let shared = state.shared();
    let id = next_id(&shared, "disc");
    let cancel = new_cancel_token();
    lock(&shared.transfers).insert(id.clone(), cancel.clone());

    emit_log(&app, format!("[easy-transfer] discovery started as {alias}"));

    // (a) Multicast announce/listen; peers emit "peer-found" (via "multicast").
    let discovery_cancel = cancel.clone();
    let discovery_app = app.clone();
    let discovery_alias = alias.clone();
    let discovery_fingerprint = fingerprint.clone();
    let on_peer = make_peer_callback(app.clone(), fingerprint.clone(), "multicast");
    let _ = tauri::async_runtime::spawn(async move {
        let result = transfer_core::discovery::discovery_loop(
            discovery_alias,
            discovery_fingerprint,
            "desktop".to_string(),
            &discovery_cancel,
            &on_peer,
        )
        .await;
        if let Err(e) = result {
            if !discovery_cancel.load(Ordering::SeqCst) {
                emit_log(
                    &discovery_app,
                    format!("[easy-transfer] discovery ended: {e:#}"),
                );
            }
        }
    });

    // (b)+(c) mDNS register + browse on a blocking thread. The engine
    // `mdns_browse_blocking` has no duration parameter: it loops
    // internally until cancelled, so a single call blocks for the
    // session; the surrounding loop only retries (~2 s cadence) if it
    // returns/errors while not cancelled. The registration handle is
    // created and held alive in this same task for the whole session
    // (mirroring CLI serve / FFI discovery lifetimes) and shut down
    // when the cancel token is set. Register/browse failures are
    // log-only and never fail the command.
    let mdns_cancel = cancel.clone();
    let mdns_app = app.clone();
    let mdns_alias = alias.clone();
    let mdns_fingerprint = fingerprint.clone();
    let mdns_on_peer = make_peer_callback(app.clone(), fingerprint.clone(), "mDNS");
    let _ = tokio::task::spawn_blocking(move || {
        let registration = match transfer_core::discovery::mdns_register(
            &mdns_alias,
            &mdns_fingerprint,
            "desktop",
            DEFAULT_PORT,
        ) {
            Ok(reg) => {
                emit_log(
                    &mdns_app,
                    format!(
                        "[easy-transfer] mDNS registered as {mdns_alias} on port {DEFAULT_PORT}"
                    ),
                );
                Some(reg)
            }
            Err(e) => {
                emit_log(
                    &mdns_app,
                    format!("[easy-transfer] mDNS register failed (continuing): {e:#}"),
                );
                None
            }
        };
        while !mdns_cancel.load(Ordering::SeqCst) {
            match transfer_core::discovery::mdns_browse_blocking(&mdns_cancel, &mdns_on_peer) {
                Ok(()) => {}
                Err(e) => {
                    if mdns_cancel.load(Ordering::SeqCst) {
                        break;
                    }
                    emit_log(
                        &mdns_app,
                        format!("[easy-transfer] mDNS browse failed (continuing): {e:#}"),
                    );
                }
            }
            if mdns_cancel.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        if let Some(reg) = registration {
            reg.shutdown();
        }
    });
    Ok(id)
}

#[tauri::command]
async fn stop_discovery(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let shared = state.shared();
    let token = lock(&shared.transfers)
        .remove(&id)
        .ok_or_else(|| format!("unknown discovery id: {id}"))?;
    token.store(true, Ordering::SeqCst);
    emit_log(&app, "[easy-transfer] discovery stopped");
    Ok(())
}

#[tauri::command]
async fn sweep_now(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let own_fingerprint = identity(&state.shared())?.fingerprint().to_string();
    let on_peer = make_peer_callback(app.clone(), own_fingerprint.clone(), "sweep");
    let cancel = new_cancel_token();
    emit_log(&app, "[easy-transfer] sweeping subnet for peers");
    // `sweep_subnet` is async (~800 ms collect), so awaiting it here is
    // the non-blocking equivalent of a spawn_blocking wrapper.
    let count = transfer_core::discovery::sweep_subnet(&cancel, &on_peer, &own_fingerprint)
        .await
        .map_err(|e| format!("{e:#}"))?;
    emit_log(
        &app,
        format!("[easy-transfer] subnet sweep found {count} peer(s)"),
    );
    Ok(count)
}

#[tauri::command]
async fn respond_prepare(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    request_id: String,
    accept: bool,
    trust: bool,
) -> Result<(), String> {
    let shared = state.shared();
    let pending = lock(&shared.pending_prepare)
        .remove(&request_id)
        .ok_or_else(|| format!("unknown prepare request: {request_id}"))?;
    // Persist trust before completing the oneshot so the sender is in
    // the trust store before the engine proceeds with the transfer.
    if accept && trust && !pending.fingerprint.is_empty() {
        let mut trust_guard = lock(&shared.trust);
        match trust_guard.as_mut() {
            Some(store) => {
                if let Err(e) =
                    store.trust(&pending.fingerprint, &pending.sender_alias, "prompt")
                {
                    emit_log(
                        &app,
                        format!(
                            "[easy-transfer] could not persist trusted sender {}: {e}",
                            pending.fingerprint
                        ),
                    );
                }
            }
            None => {
                emit_log(
                    &app,
                    "[easy-transfer] trust store not initialized; trusted sender not persisted",
                );
            }
        }
    }
    pending
        .sender
        .send(PrepareDecision { accept, trust })
        .map_err(|_| "prepare request already expired".to_string())
}

fn main() {
    // Capture Explorer-verb file args before the builder/webview starts
    // so the frontend's mount-time `take_pending_files` cannot race setup.
    let startup_files = startup_file_args();
    let shared = Arc::new(SharedState {
        pending_files: Mutex::new(startup_files.clone()),
        ..SharedState::default()
    });
    // Single-instance forwarding (Windows named pipe; no-op elsewhere):
    // a relaunch while an instance is running forwards its file args to
    // that instance and exits here, before any window is created. The
    // first instance serves the pipe on a dedicated thread; the app
    // handle is published into `launch_app_handle` during setup so the
    // thread can emit `pending-files` (paths also land in
    // `pending_files`, so pre-mount arrivals are not lost).
    let launch_app_handle = Arc::new(Mutex::new(None::<tauri::AppHandle>));
    if let Some(pipe_handle) = launch_pipe_first_instance(&startup_files) {
        spawn_launch_pipe_server(pipe_handle, shared.clone(), launch_app_handle.clone());
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState(shared))
        .setup(move |app| {
            *lock(&launch_app_handle) = Some(app.handle().clone());
            if let Ok(config_dir) = app.path().app_config_dir() {
                let state = app.state::<AppState>();
                // Retire pre-TLS trust before loading anything: v1
                // fingerprints were spoofable strings, so trusted.json
                // is renamed aside (never parsed) when no v2 store exists yet.
                let v1_trusted = config_dir.join("trusted.json");
                let v2_trusted = config_dir.join("trusted_v2.json");
                if v1_trusted.exists() && !v2_trusted.exists() {
                    if let Err(e) = std::fs::rename(
                        &v1_trusted,
                        config_dir.join("trusted.json.pretls"),
                    ) {
                        emit_log(
                            app.handle(),
                            format!(
                                "[easy-transfer] could not retire pre-TLS trusted.json: {e}"
                            ),
                        );
                    }
                }
                let _ = std::fs::create_dir_all(&config_dir);
                *lock(&state.0.config_dir) = Some(config_dir.clone());
                load_history(&state.0);
                match Identity::load_or_create(&config_dir) {
                    Ok(loaded_identity) => {
                        let fingerprint = loaded_identity.fingerprint().to_string();
                        *lock(&state.0.identity) = Some(loaded_identity);
                        emit_log(
                            app.handle(),
                            format!("[easy-transfer] identity fingerprint {fingerprint}"),
                        );
                    }
                    Err(e) => {
                        emit_log(
                            app.handle(),
                            format!("[easy-transfer] identity load failed: {e}"),
                        );
                    }
                }
                match TrustStore::load(&config_dir) {
                    Ok(store) => {
                        *lock(&state.0.trust) = Some(store);
                    }
                    Err(e) => {
                        emit_log(
                            app.handle(),
                            format!("[easy-transfer] trust store load failed: {e}"),
                        );
                    }
                }
            }

            // System tray: right-click menu; left-click shows the window.
            let show_item = MenuItem::with_id(app, "show", "Show EasyTransfer", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &quit_item])?;
            let _tray = TrayIconBuilder::new()
                .icon(Image::from_bytes(include_bytes!("../icons/icon.png"))?)
                .menu(&menu)
                .tooltip("EasyTransfer")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                })
                .build(app)?;

            // Close-to-tray: hide instead of quitting; tray "Quit"
            // (`app.exit(0)`) bypasses this and still exits.
            if let Some(window) = app.get_webview_window("main") {
                let window_for_close = window.clone();
                window.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = window_for_close.hide();
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            history_list,
            history_clear,
            engine_version,
            device_fingerprint,
            machine_name,
            hash_file,
            file_sizes,
            take_pending_files,
            default_receive_dir,
            open_folder,
            start_send,
            cancel_transfer,
            start_serve,
            stop_serve,
            start_discovery,
            stop_discovery,
            sweep_now,
            respond_prepare,
            wan_new_room_secret,
            wan_generate_typed,
            wan_device_public_key_b64,
            wan_typed_room_hex,
            wan_typed_secret_hex,
            start_wan_receive,
            start_wan_send,
            start_direct_receive,
            start_direct_send,
            hotspot_status,
            hotspot_start,
            hotspot_stop
        ])
        .run(tauri::generate_context!())
        .expect("error while running EasyTransfer");
}
