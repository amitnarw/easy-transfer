//! LAN transfer engine (own-mode framing, P3 Phase 0: mTLS over TCP).
//!
//! Flow: manifest → bitmap reply → missing chunks only → finish+verify.
//! The manifest/bitmap logic lives in [`serve_stream`], decoupled from
//! the concrete transport: LAN TCP is wrapped in TLS 1.3 mTLS with
//! fingerprint pinning (see `crate::crypto`), and later WAN transports
//! slot in behind the same `BoxedStream` + `ConnMeta` boundary
//! (docs/14-p3-wan-design.md D3/D9). There is no plain-TCP fallback.

use crate::crypto::pake::{verify_peer_tag, PakeKeys, PakeRole, PakeState};
use crate::crypto::{client_config, server_config, sha256_hex, Identity};
use crate::protocol::{
    chunk_count, chunk_len, Ack, ChunkHeader, FileEntry, Manifest, PrepareResponse,
};
use crate::signaling::SignalingClient;
use crate::store::Bitmap;
use crate::tunnel::{RELAY_CONFIRM, RELAY_HELLO, RELAY_PAKE};
use anyhow::Context;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const FINISH_ID: &str = "__FINISH__";

// ---------- progress / cancellation (embedder API) ----------

/// Which direction a [`TransferProgress`] describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressPhase {
    Sending,
    Receiving,
}

/// Point-in-time progress for the current transfer. `bytes_done` counts
/// payload bytes confirmed present at the receiver: chunks skipped via
/// resume are included from the start, so a resumed transfer's progress
/// begins partway. Sender-side `bytes_done` for sends trails by at most
/// the chunks buffered in the socket (no per-chunk ack in the protocol).
#[derive(Debug, Clone)]
pub struct TransferProgress {
    pub phase: ProgressPhase,
    pub current_file: String,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub chunks_done: u64,
    pub chunks_total: u64,
}

/// Shared flag embedders set to abort a transfer cooperatively. Checked
/// between chunks; an aborted receive keeps partial + bitmap for resume.
pub type CancelToken = Arc<AtomicBool>;

pub fn new_cancel_token() -> CancelToken {
    Arc::new(AtomicBool::new(false))
}

/// Called (throttled by chunk boundaries, ≤1 per 4 MB chunk) with progress.
pub type ProgressCallback = Arc<dyn Fn(TransferProgress) + Send + Sync + 'static>;

fn emit_progress(progress: &Option<ProgressCallback>, p: TransferProgress) {
    if let Some(cb) = progress {
        cb(p);
    }
}

pub(crate) fn check_cancelled(cancel: &CancelToken) -> anyhow::Result<()> {
    anyhow::ensure!(!cancel.load(Ordering::SeqCst), "transfer cancelled");
    Ok(())
}

// ---------- receive confirmation (embedder API) ----------

/// One file in an incoming transfer, for the accept prompt.
#[derive(Debug, Clone)]
pub struct PrepareFileInfo {
    pub name: String,
    pub size: u64,
}

/// Incoming transfer presented to the embedder before any bytes land.
#[derive(Debug, Clone)]
pub struct PrepareRequest {
    /// Sender socket address ("ip:port") on LAN, `"wan:<device_id>"` on WAN.
    pub peer: String,
    pub sender_alias: String,
    pub sender_fingerprint: String,
    pub transfer_id: String,
    pub files: Vec<PrepareFileInfo>,
    /// Transport the transfer arrived over, mirroring [`ConnMeta::via`]:
    /// `"lan"` or `"wan"`.
    pub via: String,
}

/// Blocking decision callback: return true to accept the transfer.
/// Called on the receiver thread; embedders typically show UI and wait
/// (with a timeout that defaults to reject). `None` = auto-accept (CLI).
pub type PrepareCallback = Arc<dyn Fn(PrepareRequest) -> bool + Send + Sync + 'static>;

// ---------- transport abstraction (embedder / WAN API) ----------

/// Any async byte stream the framing can run over: plain TCP in tests,
/// `tokio-rustls` TLS streams on the LAN path, and (later) WAN tunnel
/// streams. Blanket-implemented for every `AsyncRead + AsyncWrite +
/// Unpin` stream.
pub trait IoStream: AsyncRead + AsyncWrite + Unpin {}

impl<T> IoStream for T where T: AsyncRead + AsyncWrite + Unpin {}

/// A type-erased, owned stream handed to [`serve_stream`].
pub type BoxedStream = std::pin::Pin<Box<dyn IoStream + Send>>;

/// Per-connection metadata supplied by the transport layer, i.e.
/// established *before* any manifest bytes are read.
/// `sender_fingerprint` is the handshake-authenticated peer
/// fingerprint (empty only on non-TLS/test streams); the prepare gate
/// trusts this value, never the manifest's unauthenticated copy.
#[derive(Debug, Clone, Default)]
pub struct ConnMeta {
    pub peer_label: String,
    pub sender_fingerprint: String,
    /// Transport this connection arrived over: `"lan"` for the TCP/TLS
    /// listener path, `"wan"` for the signaling-tunnel path. Mirrored
    /// into [`PrepareRequest::via`] at the accept gate.
    pub via: String,
}

// ---------- framing helpers ----------

async fn write_msg<S>(stream: &mut S, v: &impl serde::Serialize) -> anyhow::Result<()>
where
    S: AsyncWriteExt + Unpin,
{
    let bytes = serde_json::to_vec(v)?;
    stream
        .write_all(&(bytes.len() as u64).to_be_bytes())
        .await?;
    stream.write_all(&bytes).await?;
    stream.flush().await?;
    Ok(())
}

async fn read_msg<S>(stream: &mut S) -> anyhow::Result<Vec<u8>>
where
    S: AsyncReadExt + Unpin,
{
    let mut lenb = [0u8; 8];
    stream.read_exact(&mut lenb).await?;
    let len = u64::from_be_bytes(lenb) as usize;
    anyhow::ensure!(len <= 64 * 1024 * 1024, "message too large: {len}");
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf).await?;
    Ok(buf)
}

// ---------- stalled-path guard + direct-path tracing ----------

/// A peer that writes into a black-holed path can block a QUIC
/// `write_all` forever: noq's idle timeout guards the receive side, but
/// the sender kept flushing chunks after the path went silent (observed
/// on mobile data, docs/15 M2h). Bound every transfer read/write so a
/// stalled path surfaces as an error the caller can retry/resume.
const STREAM_STALL_TIMEOUT_SECS: u64 = 120;

async fn stall_guard<F, T>(what: &str, fut: F) -> anyhow::Result<T>
where
    F: std::future::Future<Output = anyhow::Result<T>>,
{
    match tokio::time::timeout(
        std::time::Duration::from_secs(STREAM_STALL_TIMEOUT_SECS),
        fut,
    )
    .await
    {
        Ok(res) => res,
        Err(_) => anyhow::bail!(
            "{what} stalled for {STREAM_STALL_TIMEOUT_SECS}s (no progress); \
             the network path may have changed"
        ),
    }
}

/// Log a direct-path step. Android app stderr is not visible in logcat,
/// so route it through liblog there; desktop shells get stderr.
#[cfg(feature = "direct-iroh")]
fn log_direct(msg: &str) {
    #[cfg(target_os = "android")]
    {
        #[link(name = "log")]
        extern "C" {
            fn __android_log_write(
                prio: i32,
                tag: *const std::ffi::c_char,
                text: *const std::ffi::c_char,
            ) -> i32;
        }
        use std::ffi::CString;
        if let (Ok(tag), Ok(text)) = (CString::new("EasyTransfer"), CString::new(msg)) {
            // 4 = ANDROID_LOG_INFO
            unsafe {
                __android_log_write(4, tag.as_ptr(), text.as_ptr());
            }
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        eprintln!("{msg}");
    }
}

// ---------- manifest building ----------

fn safe_relative(p: &str) -> anyhow::Result<PathBuf> {
    let path = Path::new(p);
    for comp in path.components() {
        match comp {
            std::path::Component::Normal(_) | std::path::Component::CurDir => {}
            _ => anyhow::bail!("unsafe path in manifest: {p}"),
        }
    }
    Ok(path.to_path_buf())
}

async fn build_entry(path: &Path, chunk_size: u64) -> anyhow::Result<FileEntry> {
    let mut file = tokio::fs::File::open(path)
        .await
        .with_context(|| format!("opening {}", path.display()))?;
    let size = file.metadata().await?.len();
    let n = chunk_count(size, chunk_size);
    let mut chunk_hashes = Vec::with_capacity(n as usize);
    // Single sequential pass: per-chunk hashes feed the whole-file hash.
    let mut whole = blake3::Hasher::new();
    for i in 0..n {
        let len = chunk_len(size, chunk_size, i) as usize;
        let mut buf = vec![0u8; len];
        use tokio::io::AsyncReadExt as _;
        file.read_exact(&mut buf).await?;
        whole.update(&buf);
        chunk_hashes.push(blake3::hash(&buf).to_hex().to_string());
    }
    let whole_hex = whole.finalize().to_hex().to_string();
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    Ok(FileEntry {
        id: name.clone(),
        path: name,
        size,
        file_type: "application/octet-stream".into(),
        blake3: whole_hex,
        chunk_hashes,
        mtime: String::new(),
    })
}

// ---------- server ----------

struct Partial {
    partial_path: PathBuf,
    bitmap_path: PathBuf,
    bitmap: Bitmap,
}

/// Run one transfer over an already-established stream. The manifest
/// is read from `stream`; the prepare gate is fed the *authenticated*
/// fingerprint/label from `meta` (transport-supplied), not the
/// manifest's unauthenticated copies.
pub async fn serve_stream(
    mut stream: BoxedStream,
    meta: ConnMeta,
    dir: PathBuf,
    cancel: &CancelToken,
    progress: &Option<ProgressCallback>,
    prepare: &Option<PrepareCallback>,
) -> anyhow::Result<()> {
    let manifest_bytes = read_msg(&mut stream).await?;
    let manifest: Manifest = serde_json::from_slice(&manifest_bytes)?;
    anyhow::ensure!(manifest.chunk_size > 0, "chunk_size must be > 0");

    // Receive confirmation gate: before any partials are created, the
    // embedder decides (UI prompt, trusted-device check, auto-accept).
    // Rejection is answered in-band so the sender gets a clean error.
    check_cancelled(cancel)?;
    let accepted = match prepare {
        Some(cb) => cb(PrepareRequest {
            peer: meta.peer_label.clone(),
            // Authenticated fingerprint from the TLS handshake
            // (transport-supplied), NOT the manifest's copy, which a
            // sender can spoof freely.
            sender_fingerprint: meta.sender_fingerprint.clone(),
            sender_alias: manifest.sender_alias.clone(),
            transfer_id: manifest.transfer_id.clone(),
            via: meta.via.clone(),
            files: manifest
                .files
                .iter()
                .map(|f| PrepareFileInfo {
                    name: f.path.clone(),
                    size: f.size,
                })
                .collect(),
        }),
        None => true,
    };
    if !accepted {
        let resp = PrepareResponse {
            session_id: String::new(),
            bitmaps: Default::default(),
            accept: false,
        };
        let _ = write_msg(&mut stream, &resp).await;
        anyhow::bail!("receiver rejected transfer");
    }

    let bytes_total: u64 = manifest.files.iter().map(|e| e.size).sum();
    let chunks_total: u64 = manifest
        .files
        .iter()
        .map(|e| chunk_count(e.size, manifest.chunk_size))
        .sum();
    let mut bytes_done: u64 = 0;
    let mut chunks_done: u64 = 0;

    let mut partials: HashMap<String, Partial> = HashMap::new();
    let mut bitmaps: HashMap<String, String> = HashMap::new();

    for entry in &manifest.files {
        let rel = safe_relative(&entry.path)?;
        let final_path = dir.join(&rel);
        if let Some(parent) = final_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        // Stable naming: "<final>.et-partial" (sidecar ".et-bitmap" below).
        let partial_path = dir.join(&rel).with_extension("et-partial");
        let bitmap_path = {
            let mut p = partial_path.clone();
            p.set_extension("et-bitmap");
            p
        };

        let n = chunk_count(entry.size, manifest.chunk_size);
        let bitmap = if bitmap_path.exists() && partial_path.exists() {
            // Resume only with a sidecar bound to this exact transfer
            // + file (transfer_id, size, chunk hashes); mismatched or
            // old-format sidecars are discarded by Bitmap::load.
            Bitmap::load(
                &bitmap_path,
                &manifest.transfer_id,
                entry.size,
                &entry.chunk_hashes,
            )
            .0
        } else {
            Bitmap::new_bound(n, &manifest.transfer_id, entry.size, &entry.chunk_hashes)
        };
        // Preallocate partial file to full size.
        if !partial_path.exists() {
            tokio::fs::write(&partial_path, b"").await?;
        }
        let f = tokio::fs::OpenOptions::new()
            .write(true)
            .open(&partial_path)
            .await?;
        f.set_len(entry.size).await?;

        // Resume accounting: chunks already present count as done.
        for i in 0..n {
            if bitmap.get(i) {
                chunks_done += 1;
                bytes_done += chunk_len(entry.size, manifest.chunk_size, i);
            }
        }

        bitmaps.insert(entry.id.clone(), bitmap.to_hex());
        partials.insert(
            entry.id.clone(),
            Partial {
                partial_path,
                bitmap_path,
                bitmap,
            },
        );
    }

    let resp = PrepareResponse {
        session_id: manifest.transfer_id.clone(),
        bitmaps,
        accept: true,
    };
    write_msg(&mut stream, &resp).await?;

    emit_progress(
        progress,
        TransferProgress {
            phase: ProgressPhase::Receiving,
            current_file: manifest
                .files
                .first()
                .map(|e| e.path.clone())
                .unwrap_or_default(),
            bytes_done,
            bytes_total,
            chunks_done,
            chunks_total,
        },
    );

    // Chunk frames until FINISH.
    loop {
        check_cancelled(cancel)?;
        let hdr_bytes = stall_guard("waiting for chunk header", read_msg(&mut stream)).await?;
        let hdr: ChunkHeader = serde_json::from_slice(&hdr_bytes)?;
        if hdr.file_id == FINISH_ID {
            break;
        }
        let partial = partials
            .get_mut(&hdr.file_id)
            .with_context(|| format!("unknown file id {}", hdr.file_id))?;
        partial.bitmap.set(hdr.index);
        // Read payload and hash-verify BEFORE trusting it.
        let mut payload = vec![0u8; hdr.len as usize];
        stall_guard("reading chunk payload", async {
            stream
                .read_exact(&mut payload)
                .await
                .map_err(anyhow::Error::from)
        })
        .await?;
        let got = blake3::hash(&payload).to_hex().to_string();
        anyhow::ensure!(got == hdr.hash, "chunk {} hash mismatch", hdr.index);

        let offset = hdr.index * manifest.chunk_size;
        let mut f = tokio::fs::OpenOptions::new()
            .write(true)
            .open(&partial.partial_path)
            .await?;
        f.seek(std::io::SeekFrom::Start(offset)).await?;
        f.write_all(&payload).await?;
        f.flush().await?;
        // Persist bitmap after every chunk (spike correctness;
        // production batches to ~64 MB checkpoints — docs/06).
        partial.bitmap.save(&partial.bitmap_path)?;

        bytes_done += hdr.len;
        chunks_done += 1;
        emit_progress(
            progress,
            TransferProgress {
                phase: ProgressPhase::Receiving,
                current_file: manifest
                    .files
                    .iter()
                    .find(|e| e.id == hdr.file_id)
                    .map(|e| e.path.clone())
                    .unwrap_or_default(),
                bytes_done,
                bytes_total,
                chunks_done,
                chunks_total,
            },
        );
    }

    // Verify whole files, then rename partial -> final.
    for entry in &manifest.files {
        let partial = &partials[&entry.id];
        let whole = crate::hash::hash_file(&partial.partial_path)?;
        anyhow::ensure!(
            whole == entry.blake3,
            "whole-file hash mismatch for {}",
            entry.path
        );
        let rel = safe_relative(&entry.path)?;
        let final_path = dir.join(&rel);
        tokio::fs::rename(&partial.partial_path, &final_path).await?;
        let _ = tokio::fs::remove_file(&partial.bitmap_path).await;
    }

    write_msg(
        &mut stream,
        &Ack {
            ok: true,
            message: "complete".into(),
        },
    )
    .await?;
    Ok(())
}

/// Accept one TCP connection and drive the TLS 1.3 mTLS handshake
/// (client certificate mandatory). Returns the boxed TLS stream plus
/// metadata whose `sender_fingerprint` is the fingerprint the client
/// authenticated with during the handshake.
async fn accept_tls(
    listener: &TcpListener,
    identity: &Identity,
    cancel: &CancelToken,
) -> anyhow::Result<(BoxedStream, ConnMeta)> {
    // Poll the cancel token while idle-waiting so embedders can stop us
    // without a connection ever arriving.
    let (stream, peer) = loop {
        tokio::select! {
            res = listener.accept() => break res?,
            _ = tokio::time::sleep(std::time::Duration::from_millis(250)) => {
                check_cancelled(cancel)?;
            }
        }
    };
    eprintln!("[easy-transfer] connection from {peer}");
    let recorder = Arc::new(std::sync::Mutex::new(None::<String>));
    let config = server_config(identity, recorder.clone()).context("building TLS server config")?;
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let tls_stream = acceptor
        .accept(stream)
        .await
        .context("TLS handshake with peer")?;
    let authenticated_fp = recorder
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        .unwrap_or_default();
    let boxed: BoxedStream = Box::pin(tls_stream);
    let meta = ConnMeta {
        peer_label: peer.to_string(),
        sender_fingerprint: authenticated_fp,
        via: "lan".to_string(),
    };
    Ok((boxed, meta))
}

/// Handle exactly one TLS connection, then return. Lets embedders
/// (Android foreground service) loop themselves and react after each
/// completed/interrupted transfer (save-to-SAF, notify). Partials and
/// bound bitmaps persist for the next send resume.
#[allow(clippy::too_many_arguments)]
pub async fn serve_once_with(
    dir: PathBuf,
    port: u16,
    identity: &Identity,
    cancel: &CancelToken,
    progress: &Option<ProgressCallback>,
    prepare: &Option<PrepareCallback>,
) -> anyhow::Result<()> {
    tokio::fs::create_dir_all(&dir).await?;
    let listener = TcpListener::bind(("0.0.0.0", port)).await?;
    eprintln!(
        "[easy-transfer] listening (once, TLS) on 0.0.0.0:{port}  save-dir={}",
        dir.display()
    );
    let (stream, meta) = accept_tls(&listener, identity, cancel).await?;
    serve_stream(stream, meta, dir, cancel, progress, prepare).await
}

// ---------- client ----------

#[derive(Debug, Default)]
pub struct SendStats {
    pub bytes_sent: u64,
    pub chunks_sent: u64,
    pub chunks_skipped_resume: u64,
    pub files: usize,
    /// Fingerprint the peer authenticated with during the TLS
    /// handshake (`hex(SHA256(peer cert DER))`); empty only if the
    /// handshake did not record one (should not happen on TLS path).
    pub peer_fingerprint: String,
}

/// Deterministic transfer id: hex SHA-256 over
/// `sender_fingerprint bytes || for each file (file_name ||
/// size.to_be_bytes() || chunk_hashes joined)`. Same sender + same
/// file set always yields the same id, which binds receiver-side
/// resume bitmaps to this exact transfer.
fn compute_transfer_id(sender_fingerprint: &str, entries: &[FileEntry]) -> String {
    let mut data: Vec<u8> = Vec::new();
    data.extend_from_slice(sender_fingerprint.as_bytes());
    for entry in entries {
        let file_name = Path::new(&entry.path)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| entry.path.clone());
        data.extend_from_slice(file_name.as_bytes());
        data.extend_from_slice(&entry.size.to_be_bytes());
        data.extend_from_slice(entry.chunk_hashes.join("").as_bytes());
    }
    sha256_hex(&data)
}

/// Send one or more files to a peer (`ip:port`) over TLS 1.3 mTLS.
///
/// The manifest's `sender_fingerprint` is `identity`'s fingerprint
/// (display-only on the wire; the receiver's prepare gate uses the
/// handshake-authenticated value). If `expected_fingerprint` is
/// `Some`, the handshake fails unless the peer's certificate hashes
/// to exactly that pin; the peer's actual fingerprint is always
/// reported in `SendStats::peer_fingerprint` on success.
///
/// Resume: asks the receiver for its bitmaps and sends only missing
/// chunks — re-transfer after a 60% kill should be <2 s of data.
#[allow(clippy::too_many_arguments)]
pub async fn send_files_with(
    paths: &[PathBuf],
    peer: &str,
    identity: &Identity,
    expected_fingerprint: Option<&str>,
    chunk_size: u64,
    cancel: &CancelToken,
    progress: &Option<ProgressCallback>,
    sender_alias: &str,
) -> anyhow::Result<SendStats> {
    anyhow::ensure!(!paths.is_empty(), "nothing to send");
    let tcp_stream = TcpStream::connect(peer)
        .await
        .with_context(|| format!("connecting to {peer} (is `serve` running there?)"))?;
    tcp_stream.set_nodelay(true).ok();

    let recorder = Arc::new(Mutex::new(None::<String>));
    let config = client_config(identity, expected_fingerprint, recorder.clone())
        .context("building TLS client config")?;
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    // ServerName is only carried in SNI; our verifier pins by
    // certificate fingerprint and ignores the name.
    let host = peer.rsplit_once(':').map(|(h, _)| h).unwrap_or(peer);
    let server_name = rustls::pki_types::ServerName::try_from(host.to_string())
        .with_context(|| format!("invalid peer host {host:?} in {peer:?}"))?;
    let tls_stream = connector
        .connect(server_name, tcp_stream)
        .await
        .context("TLS handshake with peer")?;
    send_over_stream(
        Box::pin(tls_stream),
        identity,
        paths,
        chunk_size,
        cancel,
        progress,
        sender_alias,
        recorder,
    )
    .await
}

fn recorded_fingerprint(recorder: &Arc<Mutex<Option<String>>>) -> String {
    recorder
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        .unwrap_or_default()
}

/// Manifest + bitmap + chunk sending over an already-established
/// stream (LAN TLS in [`send_files_with`], WAN tunnel TLS in
/// [`send_files_wan`]). `peer_fp_recorder` is the fingerprint slot the
/// TLS verifier filled during the handshake; it becomes
/// `SendStats::peer_fingerprint`.
#[allow(clippy::too_many_arguments)]
async fn send_over_stream(
    stream: BoxedStream,
    identity: &Identity,
    paths: &[PathBuf],
    chunk_size: u64,
    cancel: &CancelToken,
    progress: &Option<ProgressCallback>,
    sender_alias: &str,
    peer_fp_recorder: Arc<Mutex<Option<String>>>,
) -> anyhow::Result<SendStats> {
    anyhow::ensure!(!paths.is_empty(), "nothing to send");
    let mut entries = Vec::new();
    for p in paths {
        entries.push(build_entry(p, chunk_size).await?);
    }
    let transfer_id = compute_transfer_id(identity.fingerprint(), &entries);
    let manifest = Manifest {
        transfer_id,
        chunk_size,
        files: entries.clone(),
        sender_alias: sender_alias.to_string(),
        sender_fingerprint: identity.fingerprint().to_string(),
    };

    let mut stream = stream;
    stall_guard("sending manifest", write_msg(&mut stream, &manifest)).await?;

    let resp_bytes = stall_guard("waiting for prepare response", read_msg(&mut stream)).await?;
    let resp: PrepareResponse = serde_json::from_slice(&resp_bytes)?;
    anyhow::ensure!(resp.accept, "receiver rejected transfer");

    // Progress totals + resume accounting (skipped chunks count as done).
    let bytes_total: u64 = entries.iter().map(|e| e.size).sum();
    let chunks_total: u64 = entries
        .iter()
        .map(|e| chunk_count(e.size, chunk_size))
        .sum();
    let mut bytes_done: u64 = 0;
    let mut chunks_done: u64 = 0;
    for entry in &entries {
        let n = chunk_count(entry.size, chunk_size);
        if let Some(hex) = resp.bitmaps.get(&entry.id) {
            let bm = Bitmap::from_hex(hex, n)?;
            for i in 0..n {
                if bm.get(i) {
                    chunks_done += 1;
                    bytes_done += chunk_len(entry.size, chunk_size, i);
                }
            }
        }
    }
    emit_progress(
        progress,
        TransferProgress {
            phase: ProgressPhase::Sending,
            current_file: entries.first().map(|e| e.path.clone()).unwrap_or_default(),
            bytes_done,
            bytes_total,
            chunks_done,
            chunks_total,
        },
    );

    let mut stats = SendStats {
        files: entries.len(),
        peer_fingerprint: recorded_fingerprint(&peer_fp_recorder),
        ..Default::default()
    };

    for (path, entry) in paths.iter().zip(entries.iter()) {
        let n = chunk_count(entry.size, chunk_size);
        let bitmap = match resp.bitmaps.get(&entry.id) {
            Some(hex) => Bitmap::from_hex(hex, n)?,
            None => Bitmap::new(n),
        };
        let mut file = tokio::fs::File::open(path).await?;
        for i in 0..n {
            check_cancelled(cancel)?;
            if bitmap.get(i) {
                stats.chunks_skipped_resume += 1;
                continue;
            }
            let len = chunk_len(entry.size, chunk_size, i);
            let start = i * chunk_size;
            file.seek(std::io::SeekFrom::Start(start)).await?;
            let mut payload = vec![0u8; len as usize];
            file.read_exact(&mut payload).await?;
            let hash = blake3::hash(&payload).to_hex().to_string();
            let hdr = ChunkHeader {
                file_id: entry.id.clone(),
                index: i,
                len,
                hash,
            };
            stall_guard("sending chunk header", write_msg(&mut stream, &hdr)).await?;
            stall_guard("sending chunk payload", async {
                stream
                    .write_all(&payload)
                    .await
                    .map_err(anyhow::Error::from)
            })
            .await?;
            stats.bytes_sent += len;
            stats.chunks_sent += 1;
            // Report every 8 chunks (32 MiB at the default chunk size) so
            // slow mobile runs show progress instead of a silent gap.
            if stats.chunks_sent % 8 == 0 {
                eprintln!(
                    "[easy-transfer] sent {} MB ({} chunks)",
                    stats.bytes_sent / (1024 * 1024),
                    stats.chunks_sent
                );
            }
            bytes_done += len;
            chunks_done += 1;
            emit_progress(
                progress,
                TransferProgress {
                    phase: ProgressPhase::Sending,
                    current_file: entry.path.clone(),
                    bytes_done,
                    bytes_total,
                    chunks_done,
                    chunks_total,
                },
            );
        }
    }

    stall_guard(
        "sending finish",
        write_msg(
            &mut stream,
            &ChunkHeader {
                file_id: FINISH_ID.into(),
                index: 0,
                len: 0,
                hash: String::new(),
            },
        ),
    )
    .await?;
    let ack_bytes = stall_guard("waiting for final ACK", read_msg(&mut stream)).await?;
    let ack: Ack = serde_json::from_slice(&ack_bytes)?;
    anyhow::ensure!(ack.ok, "receiver reported failure: {}", ack.message);
    Ok(stats)
}

// ---------- WAN pairing helpers (P3 Phase 1) ----------

/// Generate a fresh 128-bit routing room id and 128-bit pairing secret
/// (the QR payload values). The room id is only a server-visible
/// routing key (hex via [`room_id_hex`]); the secret is the SPAKE2
/// password and never reaches the signaling server.
pub fn new_room_secret() -> ([u8; 16], [u8; 16]) {
    let mut room = [0u8; 16];
    let mut secret = [0u8; 16];
    getrandom::fill(&mut room).expect("OS RNG failed while generating WAN room id");
    getrandom::fill(&mut secret).expect("OS RNG failed while generating WAN pairing secret");
    (room, secret)
}

/// Lowercase hex encoding of a room id, as used verbatim in signaling
/// `create-room`/`join-room`/`relay` messages and printed by shells.
pub fn room_id_hex(room: &[u8]) -> String {
    let mut out = String::with_capacity(room.len() * 2);
    for b in room {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

async fn recv_relay_classified(
    client: &mut SignalingClient,
    cancel: &CancelToken,
    want: u8,
    what: &str,
) -> anyhow::Result<Vec<u8>> {
    loop {
        let payload = client.recv_relay_payload(cancel).await?;
        match payload.first().copied() {
            Some(b) if b == want => return Ok(payload),
            // Pre-PAKE device-id announcements are not PAKE/confirm
            // data; the peer id they carry is captured by the client.
            Some(RELAY_HELLO) => continue,
            Some(other) => anyhow::bail!(
                "unexpected relay payload during {what}: first byte 0x{other:02x} (expected 0x{want:02x})"
            ),
            None => anyhow::bail!("empty relay payload during {what}"),
        }
    }
}

/// Drive the SPAKE2 + confirmation exchange over signaling relay.
/// Host is role A, joiner role B; SPAKE2 identities are the device_ids
/// (host = idA). If the peer device_id was not announced by the room
/// handshake, it is learned from relay traffic: we first announce our
/// own id with a `0x00` hello, and the peer's id arrives via its
/// hello (body/`from`) or the `from` on its PAKE message (which is
/// then reused as the buffered peer PAKE message).
async fn run_pake(
    client: &mut SignalingClient,
    role: PakeRole,
    secret: &[u8],
    own_device_id: &str,
    cancel: &CancelToken,
) -> anyhow::Result<PakeKeys> {
    anyhow::ensure!(!secret.is_empty(), "wan pairing secret is empty");
    if crate::signaling::wan_debug() {
        eprintln!(
            "[wan-debug] run_pake start role={role:?} peer_known={}",
            client.peer_device_id().is_some()
        );
    }
    fn start(
        role: PakeRole,
        secret: &[u8],
        own_device_id: &str,
        peer_device_id: &str,
    ) -> (PakeState, Vec<u8>) {
        match role {
            // Host is identity A; joiner is identity B (peer == host).
            PakeRole::A => {
                PakeState::start_a(secret, own_device_id.as_bytes(), peer_device_id.as_bytes())
            }
            PakeRole::B => {
                PakeState::start_b(secret, peer_device_id.as_bytes(), own_device_id.as_bytes())
            }
        }
    }

    let mut buffered_peer_pake: Option<Vec<u8>> = None;
    let (state, own_msg) = match client.peer_device_id() {
        Some(peer) => {
            let peer = peer.to_string();
            start(role, secret, own_device_id, &peer)
        }
        None => {
            // The room handshake disclosed no peer device_id (bare
            // `room-peer-joined`). Announce ours (`0x00` hello) so the
            // peer learns it from the relay `from`/hello body, then
            // wait until the peer's id is known — via its hello, or
            // via the `from` on its PAKE message (kept as buffered).
            let mut hello = Vec::with_capacity(1 + own_device_id.len());
            hello.push(RELAY_HELLO);
            hello.extend_from_slice(own_device_id.as_bytes());
            client.send_relay_payload(&hello, cancel).await?;
            while client.peer_device_id().is_none() {
                let payload = client.recv_relay_payload(cancel).await?;
                match payload.first().copied() {
                    Some(RELAY_HELLO) => {
                        if let Ok(peer) = std::str::from_utf8(&payload[1..]) {
                            client.note_peer_device_id(peer);
                        }
                    }
                    Some(RELAY_PAKE) => {
                        buffered_peer_pake = Some(payload);
                        break;
                    }
                    Some(other) => anyhow::bail!(
                        "unexpected relay payload during pake exchange: first byte 0x{other:02x}"
                    ),
                    None => anyhow::bail!("empty relay payload during pake exchange"),
                }
            }
            let peer = client
                .peer_device_id()
                .ok_or_else(|| {
                    anyhow::anyhow!("peer device_id unknown from signaling (room or relay)")
                })?
                .to_string();
            start(role, secret, own_device_id, &peer)
        }
    };

    let mut out = Vec::with_capacity(1 + own_msg.len());
    out.push(RELAY_PAKE);
    out.extend_from_slice(&own_msg);
    client.send_relay_payload(&out, cancel).await?;
    if crate::signaling::wan_debug() {
        eprintln!("[wan-debug] run_pake: sent PAKE msg");
    }

    let peer_payload = match buffered_peer_pake {
        Some(payload) => payload,
        None => recv_relay_classified(client, cancel, RELAY_PAKE, "pake exchange").await?,
    };
    if crate::signaling::wan_debug() {
        eprintln!("[wan-debug] run_pake: received peer PAKE msg, finishing");
    }
    let keys = state.finish(&peer_payload[1..])?;

    // Both sides send their tag first, then verify the peer's, so
    // neither waits on the other before speaking.
    let mut tag_msg = Vec::with_capacity(1 + keys.own_tag.len());
    tag_msg.push(RELAY_CONFIRM);
    tag_msg.extend_from_slice(&keys.own_tag);
    client.send_relay_payload(&tag_msg, cancel).await?;
    if crate::signaling::wan_debug() {
        eprintln!("[wan-debug] run_pake: sent confirm tag, awaiting peer tag");
    }

    let peer_tag_payload =
        recv_relay_classified(client, cancel, RELAY_CONFIRM, "pake confirmation").await?;
    verify_peer_tag(&keys, &peer_tag_payload[1..])?;
    if crate::signaling::wan_debug() {
        eprintln!("[wan-debug] run_pake: confirmation verified");
    }
    Ok(keys)
}

/// Receive exactly one transfer over WAN: register with signaling,
/// create the room, complete SPAKE2 pairing as host (role A), then run
/// the usual mTLS handshake *inside* the AEAD tunnel and serve one
/// transfer via [`serve_stream`] (`via: "wan"`, peer label
/// `"wan:<peer device_id>"`). `signaling_url` is the full WS endpoint
/// (e.g. `ws://127.0.0.1:8787/v1/ws`); `room_id`/`secret` are the raw
/// 16-byte values from [`new_room_secret`].
#[allow(clippy::too_many_arguments)]
pub async fn serve_wan_once(
    dir: PathBuf,
    signaling_url: &str,
    room_id: &[u8],
    secret: &[u8],
    identity: &Identity,
    device_type: &str,
    alias: &str,
    cancel: &CancelToken,
    progress: &Option<ProgressCallback>,
    prepare: &Option<PrepareCallback>,
) -> anyhow::Result<()> {
    tokio::fs::create_dir_all(&dir).await?;
    let room_hex = room_id_hex(room_id);
    let mut client =
        SignalingClient::connect_and_register(signaling_url, identity, alias, device_type, cancel)
            .await?;
    client.create_room(&room_hex, cancel).await?;
    let own_device_id = identity.device_id();
    let keys = run_pake(&mut client, PakeRole::A, secret, &own_device_id, cancel).await?;
    let peer_device_id = client.peer_device_id().unwrap_or_default().to_string();
    let (tunnel, pump) = client.into_tunnel(keys.send_key, keys.recv_key);

    let result = async {
        let recorder = Arc::new(Mutex::new(None::<String>));
        let config =
            server_config(identity, recorder.clone()).context("building TLS server config")?;
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        let tls_stream = acceptor
            .accept(tunnel)
            .await
            .context("TLS handshake over WAN tunnel")?;
        let meta = ConnMeta {
            peer_label: format!("wan:{peer_device_id}"),
            sender_fingerprint: recorded_fingerprint(&recorder),
            via: "wan".to_string(),
        };
        serve_stream(Box::pin(tls_stream), meta, dir, cancel, progress, prepare).await
    }
    .await;
    drain_pump(pump).await;
    result
}

/// Send files over WAN: register, join the host's room, complete
/// SPAKE2 pairing as joiner (role B), then the usual mTLS handshake
/// inside the AEAD tunnel, then [`send_over_stream`]. `signaling_url`
/// is the full WS endpoint; `room_id`/`secret` are the raw values the
/// host put in its QR payload (or, for the typed flow,
/// `digits.as_bytes()` / normalized-phrase bytes).
///
/// `expected_fingerprint`: `Some(fp)` pins the host certificate to
/// `fp` during the inner handshake (as carried in QR v2); `None`
/// accepts any well-formed host certificate inside the
/// already-PAKE-authenticated tunnel (TOFU) — the actual
/// fingerprint is still recorded and reported in
/// `SendStats::peer_fingerprint` for the caller's trust prompt.
#[allow(clippy::too_many_arguments)]
pub async fn send_files_wan(
    paths: &[PathBuf],
    signaling_url: &str,
    room_id: &[u8],
    secret: &[u8],
    identity: &Identity,
    device_type: &str,
    alias: &str,
    expected_fingerprint: Option<&str>,
    chunk_size: u64,
    cancel: &CancelToken,
    progress: &Option<ProgressCallback>,
) -> anyhow::Result<SendStats> {
    anyhow::ensure!(!paths.is_empty(), "nothing to send");
    let room_hex = room_id_hex(room_id);
    let mut client =
        SignalingClient::connect_and_register(signaling_url, identity, alias, device_type, cancel)
            .await?;
    client.join_room(&room_hex, cancel).await?;
    let own_device_id = identity.device_id();
    let keys = run_pake(&mut client, PakeRole::B, secret, &own_device_id, cancel).await?;
    let (tunnel, pump) = client.into_tunnel(keys.send_key, keys.recv_key);

    let result = async {
        let recorder = Arc::new(Mutex::new(None::<String>));
        let config = client_config(identity, expected_fingerprint, recorder.clone())
            .context("building TLS client config")?;
        let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
        // ServerName is only SNI here; the verifier pins by fingerprint.
        let server_name = rustls::pki_types::ServerName::try_from("localhost".to_string())
            .context("invalid tunnel server name")?;
        let tls_stream = connector
            .connect(server_name, tunnel)
            .await
            .context("TLS handshake over WAN tunnel")?;
        send_over_stream(
            Box::pin(tls_stream),
            identity,
            paths,
            chunk_size,
            cancel,
            progress,
            alias,
            recorder,
        )
        .await
    }
    .await;
    drain_pump(pump).await;
    result
}

/// Send files over WAN to a *browser* peer: register, join the host's
/// room, complete SPAKE2 pairing as joiner (role B), then run the
/// existing manifest/chunk protocol ([`send_over_stream`]) DIRECTLY
/// over the AEAD tunnel plaintext — no inner TLS client handshake,
/// no certificate.
///
/// Browser mode exists because a browser receiver cannot terminate
/// the inner mTLS layer every native WAN path runs inside the tunnel
/// (there is no TLS-terminating API in JS; docs/16). Authentication
/// here is instead the PAKE confirmation itself plus the
/// server-asserted `peer_device_id`, which is bound as the SPAKE2
/// identity for the peer side of the exchange. `expected_device_id`
/// pinning replaces cert-fingerprint pinning: `Some(id)` fails
/// *before* `run_pake` unless the server-asserted peer device_id
/// equals `id` exactly; `None` accepts the PAKE-authenticated peer
/// (TOFU). A missing/empty peer device_id after `join_room` is a
/// hard error — browser mode requires PAKE identities.
///
/// Sender-side stats semantics differ from [`send_files_wan`] in one
/// field: `send_over_stream` has no `ConnMeta` parameter on the
/// sender side (that is the receiver's `serve_stream` boundary);
/// its peer-identity slot is the TLS fingerprint recorder. Browser
/// mode pre-fills that recorder with the peer `device_id`, so
/// `SendStats::peer_fingerprint` reports the peer device_id (the
/// PAKE/server-asserted identity) instead of a certificate
/// fingerprint. Conceptually this is `peer_label:
/// "wan-browser:<peer_device_id>"`, `via: "wan-browser"`,
/// `sender_fingerprint: <peer_device_id>` — there is no certificate
/// in this mode. The 120 s stall guard inside `send_over_stream`
/// framing applies exactly as on the other paths.
#[allow(clippy::too_many_arguments)]
pub async fn send_files_wan_browser(
    paths: &[PathBuf],
    signaling_url: &str,
    room_id: &[u8],
    secret: &[u8],
    identity: &Identity,
    device_type: &str,
    alias: &str,
    expected_device_id: Option<&str>,
    chunk_size: u64,
    cancel: &CancelToken,
    progress: &Option<ProgressCallback>,
) -> anyhow::Result<SendStats> {
    anyhow::ensure!(!paths.is_empty(), "nothing to send");
    let room_hex = room_id_hex(room_id);
    let mut client =
        SignalingClient::connect_and_register(signaling_url, identity, alias, device_type, cancel)
            .await?;
    client.join_room(&room_hex, cancel).await?;
    // Browser mode has no certificate to pin, so the peer identity
    // must be known up front: the server-asserted device_id is the
    // SPAKE2 identity bound in `run_pake` below. Check it (and the
    // pin, if any) BEFORE PAKE so a mismatch never starts an exchange.
    let peer_device_id = match client.peer_device_id() {
        Some(id) if !id.is_empty() => id.to_string(),
        _ => anyhow::bail!(
            "browser mode requires PAKE identities: peer device_id unknown \
             after join_room (signaling did not assert a peer device_id)"
        ),
    };
    if let Some(expected) = expected_device_id {
        anyhow::ensure!(
            expected == peer_device_id,
            "browser peer device_id pin mismatch: expected {expected} \
             but peer announced {peer_device_id}"
        );
    }
    let own_device_id = identity.device_id();
    let keys = run_pake(&mut client, PakeRole::B, secret, &own_device_id, cancel).await?;
    let (tunnel, pump) = client.into_tunnel(keys.send_key, keys.recv_key);

    let result = async {
        // Skip the TLS client connect entirely: a browser peer
        // speaks the length-prefixed manifest framing directly on
        // the tunnel plaintext. Pre-fill the peer-fingerprint
        // recorder with the peer device_id so it is reported in
        // `SendStats::peer_fingerprint` (see doc comment).
        let recorder = Arc::new(Mutex::new(Some(peer_device_id.clone())));
        eprintln!(
            "[easy-transfer] browser-peer mode: sending to wan-browser:{peer_device_id} \
             over the PAKE tunnel (no inner TLS)"
        );
        send_over_stream(
            Box::pin(tunnel),
            identity,
            paths,
            chunk_size,
            cancel,
            progress,
            alias,
            recorder,
        )
        .await
    }
    .await;
    drain_pump(pump).await;
    result
}

// ---------- P3 Phase 3 direct transport (docs/15, feature `direct-iroh`) ----------

/// How long the sender waits for a direct iroh connection after the
/// receiver offered its live address over the authenticated tunnel.
#[cfg(feature = "direct-iroh")]
const DIRECT_CONNECT_TIMEOUT_SECS: u64 = 30;
/// How long the sender waits for the receiver's offer *status byte*
/// (the receiver binds its endpoint and waits for a home relay first,
/// bounded by `DIRECT_BIND_TIMEOUT_SECS` + `DIRECT_ONLINE_TIMEOUT_SECS`
/// = 20s in `direct.rs`, so 30s covers a direct-aware receiver with
/// margin). A tunnel-only receiver (`serve_wan_once`, e.g. an older
/// APK/GUI tunnel serve) never writes a status byte: on this
/// timeout the sender falls back to the tunnel *without* writing a
/// decision byte — that peer is already reading manifest framing
/// (`serve_stream`/`read_msg`), so any decision byte would corrupt it.
/// See [`wait_for_direct_offer`].
#[cfg(feature = "direct-iroh")]
const DIRECT_OFFER_TIMEOUT_SECS: u64 = 30;
/// How long the receiver waits for the sender's direct/tunnel
/// decision. Covers the sender's bind (<=20s) + connect (30s) timeouts
/// plus margin.
#[cfg(feature = "direct-iroh")]
const DIRECT_DECISION_TIMEOUT_SECS: u64 = 60;
/// How long the receiver's concurrent accept waits for the direct
/// connection. Must cover the sender's bind (<=20s) + connect (30s)
/// timeouts (the accept races the dial, not the decision) plus margin.
#[cfg(feature = "direct-iroh")]
const DIRECT_ACCEPT_TIMEOUT_SECS: u64 = 65;

/// Control bytes exchanged inside the authenticated tunnel TLS stream
/// before any transfer data (docs/15 M2g): the receiver offers its
/// live iroh `EndpointAddr` (or `TUNNEL` when direct is unavailable),
/// the sender answers with the path it will use.
#[cfg(feature = "direct-iroh")]
const DIRECT_CTRL_TUNNEL: u8 = 0x00;
#[cfg(feature = "direct-iroh")]
const DIRECT_CTRL_OFFER: u8 = 0x01;

/// Write the receiver's address offer (or `TUNNEL`) on the control
/// stream. The payload is length-prefixed JSON of iroh's `EndpointAddr`
/// (relay URL + IP candidates + endpoint id).
#[cfg(feature = "direct-iroh")]
async fn write_direct_offer<S: AsyncWrite + Unpin>(
    stream: &mut S,
    addr_json: Option<&[u8]>,
) -> anyhow::Result<()> {
    match addr_json {
        Some(bytes) => {
            anyhow::ensure!(bytes.len() <= 64 * 1024, "direct offer too large");
            stream.write_all(&[DIRECT_CTRL_OFFER]).await?;
            stream
                .write_all(&(bytes.len() as u32).to_be_bytes())
                .await?;
            stream.write_all(bytes).await?;
        }
        None => stream.write_all(&[DIRECT_CTRL_TUNNEL]).await?,
    }
    stream.flush().await.context("flushing direct offer")?;
    Ok(())
}

/// Read only the receiver's offer status byte. Split from the rest of
/// the offer so the sender can bound *only* this byte with the
/// tunnel-fallback timeout (see [`wait_for_direct_offer`]): once a
/// status byte has arrived the sender is committed to the direct
/// protocol and must not fall back mid-offer.
#[cfg(feature = "direct-iroh")]
async fn read_direct_offer_status<S: AsyncRead + Unpin>(stream: &mut S) -> anyhow::Result<u8> {
    let mut status = [0u8; 1];
    stream
        .read_exact(&mut status)
        .await
        .context("reading direct offer status")?;
    Ok(status[0])
}

/// Read the rest of the receiver's offer after its status byte:
/// `None` = use the tunnel, `Some(json)` = dial the encoded
/// `EndpointAddr`.
#[cfg(feature = "direct-iroh")]
async fn read_direct_offer_rest<S: AsyncRead + Unpin>(
    stream: &mut S,
    status: u8,
) -> anyhow::Result<Option<Vec<u8>>> {
    if status == DIRECT_CTRL_TUNNEL {
        return Ok(None);
    }
    anyhow::ensure!(
        status == DIRECT_CTRL_OFFER,
        "unexpected direct offer status 0x{status:02x}"
    );
    let mut len = [0u8; 4];
    stream
        .read_exact(&mut len)
        .await
        .context("reading direct offer length")?;
    let len = u32::from_be_bytes(len) as usize;
    anyhow::ensure!(len <= 64 * 1024, "direct offer too large ({len} bytes)");
    let mut buf = vec![0u8; len];
    stream
        .read_exact(&mut buf)
        .await
        .context("reading direct offer payload")?;
    Ok(Some(buf))
}

/// Outcome of waiting for the receiver's offer status byte.
#[cfg(feature = "direct-iroh")]
enum DirectOfferWait {
    /// A status byte arrived: `Some(json)` = dial that address,
    /// `None` = the receiver explicitly offered tunnel-only.
    Offered(Option<Vec<u8>>),
    /// No status byte arrived within the timeout.
    NoOffer,
}

/// Wait for the receiver's direct offer, falling back to
/// [`DirectOfferWait::NoOffer`] if no status byte arrives in time.
///
/// Protocol safety of the fallback: a tunnel-only receiver
/// (`serve_wan_once` — e.g. `serve --signaling …` without `--direct`,
/// or the tunnel serve in the Android/GUI shells) writes nothing after
/// the tunnel TLS handshake; it is blocked in `serve_stream` reading
/// the length-prefixed manifest. The status read below polls for
/// exactly 1 byte, so on timeout it has consumed nothing (any TLS
/// plaintext the stream buffered internally stays in the stream, not
/// in the dropped future). The sender can therefore start the manifest
/// on the same stream with byte alignment intact on both sides — and
/// must *not* write a decision byte first, unlike the offer-present
/// fallback path (`write_direct_decision(false)`), because that byte
/// would be read as the first manifest length-prefix byte. Conversely, a
/// direct-aware receiver always answers within its bounded bind
/// (bind <=10s + online <=10s, `direct.rs`), well inside the caller's
/// 30s status timeout, so the timeout does not fire against it in
/// practice; and once a status byte *has* arrived the sender is
/// committed — a stalled rest-of-offer is a hard error, never a
/// fallback that would race a late offer/decision exchange.
#[cfg(feature = "direct-iroh")]
async fn wait_for_direct_offer<S: AsyncRead + Unpin>(
    stream: &mut S,
    timeout_dur: std::time::Duration,
) -> anyhow::Result<DirectOfferWait> {
    match tokio::time::timeout(timeout_dur, read_direct_offer_status(stream)).await {
        Err(_) => Ok(DirectOfferWait::NoOffer),
        Ok(Err(e)) => Err(e.context("waiting for direct address offer")),
        Ok(Ok(status)) => {
            let offer = tokio::time::timeout(timeout_dur, read_direct_offer_rest(stream, status))
                .await
                .context("reading direct address offer")??;
            Ok(DirectOfferWait::Offered(offer))
        }
    }
}

#[cfg(feature = "direct-iroh")]
async fn write_direct_decision<S: AsyncWrite + Unpin>(
    stream: &mut S,
    direct: bool,
) -> anyhow::Result<()> {
    stream
        .write_all(&[if direct {
            DIRECT_CTRL_OFFER
        } else {
            DIRECT_CTRL_TUNNEL
        }])
        .await?;
    stream.flush().await.context("flushing direct decision")?;
    Ok(())
}

#[cfg(feature = "direct-iroh")]
async fn read_direct_decision<S: AsyncRead + Unpin>(stream: &mut S) -> anyhow::Result<bool> {
    let mut b = [0u8; 1];
    stream
        .read_exact(&mut b)
        .await
        .context("reading direct decision")?;
    match b[0] {
        DIRECT_CTRL_OFFER => Ok(true),
        DIRECT_CTRL_TUNNEL => Ok(false),
        other => anyhow::bail!("unexpected direct decision 0x{other:02x}"),
    }
}

#[cfg(feature = "direct-iroh")]
fn direct_disabled() -> bool {
    std::env::var("ET_DIRECT_DISABLE")
        .map(|v| v == "1")
        .unwrap_or(false)
}

/// Receive exactly one transfer over the direct transport: register,
/// create the room, SPAKE2 as host (identical to [`serve_wan_once`]),
/// authenticate the tunnel, then offer our live iroh `EndpointAddr`
/// (relay + IP candidates) to the sender over that tunnel and serve
/// whichever path the sender chose (`via: "wan-p2p"` or `"wan"`).
///
/// Exchanging the address over the already-authenticated tunnel avoids
/// iroh's DNS publication timing: a receiver that just bound its
/// endpoint has no published record yet, and dial-by-id fails until one
/// appears (observed in M2g, docs/15). `ET_DIRECT_DISABLE=1` offers
/// `TUNNEL` so both sides use the tunneling path immediately. The
/// endpoint bind is bounded (bind + home-relay waits, `direct.rs`), so
/// this side always answers — address offer or `TUNNEL` — promptly; a
/// sender that is itself tunnel-only never reads the offer, which is
/// a caller flag mismatch outside this function's contract.
#[cfg(feature = "direct-iroh")]
#[allow(clippy::too_many_arguments)]
pub async fn serve_direct_once(
    dir: PathBuf,
    signaling_url: &str,
    room_id: &[u8],
    secret: &[u8],
    identity: &Identity,
    device_type: &str,
    alias: &str,
    cancel: &CancelToken,
    progress: &Option<ProgressCallback>,
    prepare: &Option<PrepareCallback>,
) -> anyhow::Result<()> {
    use crate::direct::{
        addr_summary, bind_direct_endpoint, endpoint_device_id, spawn_path_log, DirectStream,
    };

    let t0 = std::time::Instant::now();
    tokio::fs::create_dir_all(&dir).await?;
    let room_hex = room_id_hex(room_id);
    let mut client =
        SignalingClient::connect_and_register(signaling_url, identity, alias, device_type, cancel)
            .await?;
    client.create_room(&room_hex, cancel).await?;
    let own_device_id = identity.device_id();
    let keys = run_pake(&mut client, PakeRole::A, secret, &own_device_id, cancel).await?;
    let peer_device_id = client.peer_device_id().unwrap_or_default().to_string();

    let (tunnel, pump) = client.into_tunnel(keys.send_key, keys.recv_key);
    let mut endpoint: Option<iroh::Endpoint> = None;
    let result = async {
        // Authenticated control stream over the signaling tunnel. Both
        // peers speak the same TLS+mTLS session used for the fallback
        // transfer, so the direct offer is encrypted and the peer is
        // pinned by the existing identity checks.
        let recorder = Arc::new(Mutex::new(None::<String>));
        let config =
            server_config(identity, recorder.clone()).context("building TLS server config")?;
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        let mut tls_stream = acceptor
            .accept(tunnel)
            .await
            .context("TLS handshake over WAN tunnel")?;
        log_direct(&format!(
            "[direct-recv +{}ms] tunnel TLS+mTLS ready",
            t0.elapsed().as_millis()
        ));

        if !direct_disabled() && !peer_device_id.is_empty() {
            match bind_direct_endpoint(identity).await {
                Ok(ep) => {
                    let mut addr = ep.addr();
                    // Trial/Gate-5 diagnostic: constrain advertised
                    // candidate kinds. `relay-only` proves the relay
                    // path; `ip-only` proves holepunching without it.
                    match std::env::var("ET_DIRECT_ADVERTISE").as_deref() {
                        Ok("relay-only") => addr.addrs.retain(|a| a.is_relay()),
                        Ok("ip-only") => addr.addrs.retain(|a| a.is_ip()),
                        _ => {}
                    }
                    eprintln!("[direct] offering {}", addr_summary(&addr));
                    log_direct(&format!(
                        "[direct-recv +{}ms] endpoint bound; offering {} addrs",
                        t0.elapsed().as_millis(),
                        addr.addrs.len()
                    ));
                    let json = serde_json::to_vec(&addr).context("encoding direct address")?;
                    write_direct_offer(&mut tls_stream, Some(&json)).await?;
                    endpoint = Some(ep);
                }
                Err(e) => {
                    eprintln!("[direct] endpoint bind failed ({e:#}); tunnel only");
                    write_direct_offer(&mut tls_stream, None).await?;
                }
            }
        } else {
            log_direct(&format!(
                "[direct-recv +{}ms] offering tunnel-only (direct disabled or peer unknown)",
                t0.elapsed().as_millis()
            ));
            write_direct_offer(&mut tls_stream, None).await?;
        }

        if let Some(ep) = endpoint.as_ref() {
            // Accept concurrently with the sender's dial: iroh only
            // completes the QUIC handshake once the server accepts the
            // incoming connection. Accepting *after* reading the
            // decision (which the sender writes only after its connect
            // returns) deadlocks — both sides time out (confirmed with
            // `dial_probe delayed`, docs/15 M2h).
            let accept_task = tokio::spawn({
                let ep = ep.clone();
                async move {
                    let incoming = tokio::time::timeout(
                        std::time::Duration::from_secs(DIRECT_ACCEPT_TIMEOUT_SECS),
                        ep.accept(),
                    )
                    .await
                    .context("waiting for direct connection")?
                    .context("direct endpoint closed while awaiting connection")?;
                    incoming
                        .accept()
                        .context("accept() refused direct connection")?
                        .await
                        .context("accepting direct connection")
                }
            });
            let decision = tokio::time::timeout(
                std::time::Duration::from_secs(DIRECT_DECISION_TIMEOUT_SECS),
                read_direct_decision(&mut tls_stream),
            )
            .await
            .context("waiting for direct decision")??;
            log_direct(&format!(
                "[direct-recv +{}ms] decision={}",
                t0.elapsed().as_millis(),
                if decision { "direct" } else { "tunnel" }
            ));
            if decision {
                // The sender already connected over iroh; this TLS
                // session has served its purpose (offer + decision).
                drop(tls_stream);
                let conn = accept_task.await.context("direct accept task panicked")??;
                log_direct(&format!(
                    "[direct-recv +{}ms] iroh connection accepted",
                    t0.elapsed().as_millis()
                ));
                anyhow::ensure!(
                    endpoint_device_id(conn.remote_id()) == peer_device_id,
                    "direct peer device_id mismatch (remote {})",
                    conn.remote_id()
                );
                log_direct(&format!(
                    "[direct-recv +{}ms] peer device_id verified",
                    t0.elapsed().as_millis()
                ));
                spawn_path_log(conn.clone());
                let (send_half, recv_half) =
                    conn.accept_bi().await.context("accept_bi over direct")?;
                log_direct(&format!(
                    "[direct-recv +{}ms] direct bi stream accepted",
                    t0.elapsed().as_millis()
                ));
                let stream = DirectStream::new(send_half, recv_half);
                let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(
                    server_config(identity, recorder.clone())
                        .context("building TLS server config")?,
                ));
                let tls_direct = acceptor
                    .accept(stream)
                    .await
                    .context("TLS handshake over direct transport")?;
                log_direct(&format!(
                    "[direct-recv +{}ms] direct TLS+mTLS ready; serving",
                    t0.elapsed().as_millis()
                ));
                let meta = ConnMeta {
                    peer_label: format!("wan-p2p:{peer_device_id}"),
                    sender_fingerprint: recorded_fingerprint(&recorder),
                    via: "wan-p2p".to_string(),
                };
                let r =
                    serve_stream(Box::pin(tls_direct), meta, dir, cancel, progress, prepare).await;
                match &r {
                    Ok(()) => log_direct(&format!(
                        "[direct-recv +{}ms] serve done (transfer complete)",
                        t0.elapsed().as_millis()
                    )),
                    Err(e) => log_direct(&format!(
                        "[direct-recv +{}ms] serve error: {e:#}",
                        t0.elapsed().as_millis()
                    )),
                }
                // Graceful completion: the sender closes after reading our
                // final response; closing first can discard that response
                // in flight (observed in phone trials, docs/15). Wait for
                // the peer to close (bounded), then close our side.
                let _ =
                    tokio::time::timeout(std::time::Duration::from_secs(10), conn.closed()).await;
                conn.close(0u32.into(), b"done");
                return r;
            }
            // Sender fell back to the tunnel: stop waiting for a direct
            // connection and serve on the already-authenticated TLS
            // stream.
            accept_task.abort();
            log_direct(&format!(
                "[direct-recv +{}ms] fallback: serving on the WAN tunnel",
                t0.elapsed().as_millis()
            ));
        }

        let meta = ConnMeta {
            peer_label: format!("wan:{peer_device_id}"),
            sender_fingerprint: recorded_fingerprint(&recorder),
            via: "wan".to_string(),
        };
        serve_stream(Box::pin(tls_stream), meta, dir, cancel, progress, prepare).await
    }
    .await;

    if let Some(ep) = &endpoint {
        crate::direct::deregister_direct_endpoint(ep);
        ep.close().await;
    }
    drain_pump(pump).await;
    result
}

/// Send files over the direct transport: register, join the room,
/// SPAKE2 as joiner (identical to [`send_files_wan`]), authenticate
/// the tunnel, receive the receiver's live iroh `EndpointAddr` over
/// it, then dial that address and run mTLS inside the stream (`via`
/// on the peer side records `"wan-p2p"`). Any pre-connect failure
/// falls back to the same authenticated tunnel stream, which is
/// already open — no second handshake and no window where the
/// receiver waits for a direct connection that will never come
/// (observed as mutual TLS EOF in M2g, docs/15).
#[cfg(feature = "direct-iroh")]
#[allow(clippy::too_many_arguments)]
pub async fn send_files_direct(
    paths: &[PathBuf],
    signaling_url: &str,
    room_id: &[u8],
    secret: &[u8],
    identity: &Identity,
    device_type: &str,
    alias: &str,
    expected_fingerprint: Option<&str>,
    chunk_size: u64,
    cancel: &CancelToken,
    progress: &Option<ProgressCallback>,
) -> anyhow::Result<SendStats> {
    use crate::direct::{
        addr_summary, bind_direct_endpoint, endpoint_device_id, spawn_path_log, DirectStream,
        DIRECT_ALPN,
    };

    anyhow::ensure!(!paths.is_empty(), "nothing to send");
    let t0 = std::time::Instant::now();
    let room_hex = room_id_hex(room_id);
    let mut client =
        SignalingClient::connect_and_register(signaling_url, identity, alias, device_type, cancel)
            .await?;
    client.join_room(&room_hex, cancel).await?;
    let own_device_id = identity.device_id();
    let keys = run_pake(&mut client, PakeRole::B, secret, &own_device_id, cancel).await?;
    let peer_device_id = client.peer_device_id().unwrap_or_default().to_string();

    let (tunnel, pump) = client.into_tunnel(keys.send_key, keys.recv_key);
    let mut endpoint: Option<iroh::Endpoint> = None;
    let result = async {
        let recorder = Arc::new(Mutex::new(None::<String>));
        let config = client_config(identity, expected_fingerprint, recorder.clone())
            .context("building TLS client config")?;
        let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
        let server_name = rustls::pki_types::ServerName::try_from("localhost".to_string())
            .context("invalid tunnel server name")?;
        let mut tls_stream = connector
            .connect(server_name.clone(), tunnel)
            .await
            .context("TLS handshake over WAN tunnel")?;
        log_direct(&format!(
            "[direct +{}ms] tunnel TLS+mTLS ready",
            t0.elapsed().as_millis()
        ));

        // The receiver offers its live iroh address on the
        // authenticated control stream, so the dial does not depend on
        // DNS publication timing (docs/15 M2g). A tunnel-only receiver
        // never sends an offer (it is waiting for the manifest): wait
        // boundedly for the status byte, then fall through to the
        // tunnel with no decision byte written — see
        // `wait_for_direct_offer` for why the stream stays aligned.
        // This is the Gate-5 firewall case's other half: UDP-blocked
        // direct transport must degrade to the tunnel, not hard-error.
        let offer = match wait_for_direct_offer(
            &mut tls_stream,
            std::time::Duration::from_secs(DIRECT_OFFER_TIMEOUT_SECS),
        )
        .await?
        {
            DirectOfferWait::Offered(offer) => offer,
            DirectOfferWait::NoOffer => {
                log_direct(&format!(
                    "[direct +{}ms] no direct offer within {DIRECT_OFFER_TIMEOUT_SECS}s; \
                     peer is tunnel-only or direct unavailable — falling back to the WAN tunnel \
                     (no decision byte; peer expects manifest framing)",
                    t0.elapsed().as_millis()
                ));
                None
            }
        };
        log_direct(&format!(
            "[direct +{}ms] offer received: {}",
            t0.elapsed().as_millis(),
            if offer.is_some() {
                "address present"
            } else {
                "tunnel-only"
            }
        ));

        if let Some(json) = offer.as_deref() {
            let conn = if direct_disabled() || peer_device_id.is_empty() {
                eprintln!("[direct] disabled; using WAN tunnel");
                None
            } else {
                match serde_json::from_slice::<iroh::EndpointAddr>(json) {
                    Ok(addr) if endpoint_device_id(addr.id) != peer_device_id => {
                        eprintln!("[direct] offered endpoint id does not match peer; using tunnel");
                        None
                    }
                    Ok(addr) if addr.is_empty() => {
                        eprintln!("[direct] offer has no usable address; using tunnel");
                        None
                    }
                    Ok(addr) => {
                        eprintln!("[direct] peer offered {}", addr_summary(&addr));
                        match bind_direct_endpoint(identity).await {
                            Ok(ep) => {
                                match tokio::time::timeout(
                                    std::time::Duration::from_secs(DIRECT_CONNECT_TIMEOUT_SECS),
                                    ep.connect(addr, DIRECT_ALPN),
                                )
                                .await
                                {
                                    Ok(Ok(conn)) => {
                                        log_direct(&format!(
                                            "[direct +{}ms] iroh connected; sending decision",
                                            t0.elapsed().as_millis()
                                        ));
                                        endpoint = Some(ep);
                                        Some(conn)
                                    }
                                    Ok(Err(e)) => {
                                        eprintln!(
                                            "[direct] connect failed ({e:#}); using WAN tunnel"
                                        );
                                        crate::direct::deregister_direct_endpoint(&ep);
                                        ep.close().await;
                                        None
                                    }
                                    Err(_) => {
                                        eprintln!(
                                            "[direct] connect timed out after \
                                             {DIRECT_CONNECT_TIMEOUT_SECS}s; using WAN tunnel"
                                        );
                                        crate::direct::deregister_direct_endpoint(&ep);
                                        ep.close().await;
                                        None
                                    }
                                }
                            }
                            Err(e) => {
                                eprintln!(
                                    "[direct] endpoint bind failed ({e:#}); using WAN tunnel"
                                );
                                None
                            }
                        }
                    }
                    Err(e) => {
                        eprintln!("[direct] invalid address offer ({e:#}); using tunnel");
                        None
                    }
                }
            };

            if let Some(conn) = conn {
                anyhow::ensure!(
                    endpoint_device_id(conn.remote_id()) == peer_device_id,
                    "direct peer device_id mismatch (remote {})",
                    conn.remote_id()
                );
                // QUIC is up: tell the receiver to accept over iroh,
                // release the control stream, and run the transfer on
                // the direct connection.
                write_direct_decision(&mut tls_stream, true).await?;
                log_direct(&format!(
                    "[direct +{}ms] decision=direct sent; dropping tunnel",
                    t0.elapsed().as_millis()
                ));
                drop(tls_stream);
                spawn_path_log(conn.clone());
                let (send_half, recv_half) = conn.open_bi().await.context("open_bi over direct")?;
                log_direct(&format!(
                    "[direct +{}ms] direct bi stream open",
                    t0.elapsed().as_millis()
                ));
                let stream = DirectStream::new(send_half, recv_half);
                let tls_direct = connector
                    .connect(server_name, stream)
                    .await
                    .context("TLS handshake over direct transport")?;
                log_direct(&format!(
                    "[direct +{}ms] direct TLS+mTLS ready; sending file data",
                    t0.elapsed().as_millis()
                ));
                let r = send_over_stream(
                    Box::pin(tls_direct),
                    identity,
                    paths,
                    chunk_size,
                    cancel,
                    progress,
                    alias,
                    recorder,
                )
                .await;
                match &r {
                    Ok(stats) => log_direct(&format!(
                        "[direct +{}ms] send done: {} MB, {} chunks sent, {} skipped",
                        t0.elapsed().as_millis(),
                        stats.bytes_sent / (1024 * 1024),
                        stats.chunks_sent,
                        stats.chunks_skipped_resume
                    )),
                    Err(e) => log_direct(&format!(
                        "[direct +{}ms] send error: {e:#}",
                        t0.elapsed().as_millis()
                    )),
                }
                conn.close(0u32.into(), b"done");
                return r;
            }

            // Pre-connect failure: tell the receiver explicitly so it
            // serves on the same control stream (no second handshake).
            write_direct_decision(&mut tls_stream, false).await?;
            log_direct(&format!(
                "[direct +{}ms] decision=tunnel sent; falling back on the tunnel",
                t0.elapsed().as_millis()
            ));
        }

        send_over_stream(
            Box::pin(tls_stream),
            identity,
            paths,
            chunk_size,
            cancel,
            progress,
            alias,
            recorder,
        )
        .await
    }
    .await;
    if let Some(ep) = &endpoint {
        crate::direct::deregister_direct_endpoint(ep);
        ep.close().await;
    }
    drain_pump(pump).await;
    result
}

/// Let the signaling pump drain queued relay frames to the WebSocket
/// (the tunnel is already dropped, so its channel closes after the
/// queued tail — e.g. the final Ack — is forwarded) before aborting
/// it as a backstop. Aborting immediately could discard that tail.
async fn drain_pump(mut pump: tokio::task::JoinHandle<()>) {
    let drained = tokio::time::timeout(std::time::Duration::from_secs(5), &mut pump).await;
    if drained.is_err() {
        pump.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    #[tokio::test]
    async fn cancelled_send_aborts_and_keeps_receiver_partial() {
        let base = std::env::temp_dir().join(format!("et-cancel-test-{}", std::process::id()));
        let src_dir = base.join("src");
        let recv_dir = base.join("recv");
        tokio::fs::create_dir_all(&src_dir).await.unwrap();
        tokio::fs::create_dir_all(&recv_dir).await.unwrap();
        let src_file = src_dir.join("big.bin");
        tokio::fs::write(&src_file, vec![7u8; 16 * 1024 * 1024])
            .await
            .unwrap();

        // Pick a free port, then hand it to serve_once_with.
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let send_identity = Identity::load_or_create(&base.join("send-id")).unwrap();
        let recv_identity = Identity::load_or_create(&base.join("recv-id")).unwrap();
        let recv_fp = recv_identity.fingerprint().to_string();

        let recv_token = new_cancel_token();
        let recv_task = tokio::spawn(async move {
            serve_once_with(recv_dir, port, &recv_identity, &recv_token, &None, &None).await
        });
        // Give serve_once_with a moment to bind (loopback bind is fast).
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;

        let seen: Arc<StdMutex<Vec<TransferProgress>>> = Arc::new(StdMutex::new(Vec::new()));
        let cancel = new_cancel_token();
        let seen2 = seen.clone();
        let cancel2 = cancel.clone();
        let progress: Option<ProgressCallback> = Some(Arc::new(move |p| {
            // Cancel mid-transfer: flip the token once 2 chunks are sent.
            // (A pre-cancelled token would send zero chunks and the
            // receiver would never persist a bitmap to assert on.)
            if p.chunks_done >= 2 {
                cancel2.store(true, Ordering::SeqCst);
            }
            seen2.lock().unwrap().push(p);
        }));

        let err = send_files_with(
            std::slice::from_ref(&src_file),
            &format!("127.0.0.1:{port}"),
            &send_identity,
            Some(&recv_fp),
            crate::protocol::CHUNK_SIZE,
            &cancel,
            &progress,
            "",
        )
        .await
        .unwrap_err();
        assert!(
            format!("{err:#}").contains("cancelled"),
            "expected cancellation error, got: {err:#}"
        );

        // Receiver sees the dropped connection and errors out; the
        // partial + bitmap remain on disk for a later resume, and no
        // final file is produced.
        let recv_err = recv_task.await.unwrap().unwrap_err();
        let recv_msg = format!("{recv_err:#}").to_lowercase();
        assert!(
            recv_msg.contains("unexpected end of file")
                || recv_msg.contains("early eof")
                || recv_msg.contains("failed to fill whole buffer")
                || recv_msg.contains("unexpected eof")
                || recv_msg.contains("connection closed")
                || recv_msg.contains("tls")
                || recv_msg.contains("alert"),
            "expected EOF/closed-connection interruption, got: {recv_err:#}"
        );

        let snapshots = seen.lock().unwrap();
        assert!(
            snapshots
                .iter()
                .any(|p| p.phase == ProgressPhase::Sending && p.bytes_total == 16 * 1024 * 1024),
            "expected an initial Sending progress snapshot, got: {snapshots:?}"
        );
        drop(snapshots);

        let partial = base.join("recv").join("big.et-partial");
        let bitmap = base.join("recv").join("big.et-bitmap");
        let final_file = base.join("recv").join("big.bin");
        assert!(partial.exists(), "partial file should be kept for resume");
        assert!(bitmap.exists(), "bitmap should be kept for resume");
        assert!(!final_file.exists(), "no final file may appear on cancel");

        let _ = tokio::fs::remove_dir_all(&base).await;
    }

    #[tokio::test]
    async fn rejected_prepare_aborts_before_any_partial() {
        let base = std::env::temp_dir().join(format!("et-reject-test-{}", std::process::id()));
        let src_dir = base.join("src");
        let recv_dir = base.join("recv");
        tokio::fs::create_dir_all(&src_dir).await.unwrap();
        tokio::fs::create_dir_all(&recv_dir).await.unwrap();
        let src_file = src_dir.join("small.bin");
        tokio::fs::write(&src_file, vec![3u8; 1024 * 1024])
            .await
            .unwrap();

        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let send_identity = Identity::load_or_create(&base.join("send-id")).unwrap();
        let recv_identity = Identity::load_or_create(&base.join("recv-id")).unwrap();
        let recv_fp = recv_identity.fingerprint().to_string();
        let sender_fp = send_identity.fingerprint().to_string();

        let prepare: Option<PrepareCallback> = Some(Arc::new(move |req| {
            assert_eq!(req.files.len(), 1);
            assert_eq!(req.files[0].name, "small.bin");
            // Gate sees the handshake-authenticated fingerprint of the
            // sender identity, not a caller-supplied manifest string.
            assert_eq!(req.sender_fingerprint, sender_fp);
            false // reject
        }));
        let recv_token = new_cancel_token();
        let recv_task = tokio::spawn(async move {
            serve_once_with(recv_dir, port, &recv_identity, &recv_token, &None, &prepare).await
        });
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;

        let err = send_files_with(
            std::slice::from_ref(&src_file),
            &format!("127.0.0.1:{port}"),
            &send_identity,
            Some(&recv_fp),
            crate::protocol::CHUNK_SIZE,
            &new_cancel_token(),
            &None,
            "tester",
        )
        .await
        .unwrap_err();
        assert!(
            format!("{err:#}").contains("rejected"),
            "expected rejection error, got: {err:#}"
        );

        let recv_err = recv_task.await.unwrap().unwrap_err();
        assert!(
            format!("{recv_err:#}").contains("rejected"),
            "expected receiver rejection, got: {recv_err:#}"
        );
        assert!(
            !base.join("recv").join("small.et-partial").exists(),
            "no partial may be created when rejected at prepare"
        );
        let _ = tokio::fs::remove_dir_all(&base).await;
    }

    #[test]
    fn transfer_id_is_deterministic() {
        let entry = FileEntry {
            id: "a.bin".to_string(),
            path: "a.bin".to_string(),
            size: 10,
            file_type: "application/octet-stream".to_string(),
            blake3: "00".to_string(),
            chunk_hashes: vec!["aa".to_string()],
            mtime: String::new(),
        };
        let id1 = compute_transfer_id("sender-fp", std::slice::from_ref(&entry));
        let id2 = compute_transfer_id("sender-fp", std::slice::from_ref(&entry));
        assert_eq!(id1, id2);
        assert_eq!(id1.len(), 64);
        assert_ne!(
            id1,
            compute_transfer_id("other-fp", std::slice::from_ref(&entry))
        );
        let mut bigger = entry.clone();
        bigger.size = 11;
        assert_ne!(
            id1,
            compute_transfer_id("sender-fp", std::slice::from_ref(&bigger))
        );
    }

    #[tokio::test]
    async fn tls_happy_path_with_correct_pin() {
        let base = std::env::temp_dir().join(format!("et-happy-test-{}", std::process::id()));
        let src_dir = base.join("src");
        let recv_dir = base.join("recv");
        tokio::fs::create_dir_all(&src_dir).await.unwrap();
        tokio::fs::create_dir_all(&recv_dir).await.unwrap();
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let src_file = src_dir.join("small.bin");
        tokio::fs::write(&src_file, &data).await.unwrap();

        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let send_identity = Identity::load_or_create(&base.join("send-id")).unwrap();
        let recv_identity = Identity::load_or_create(&base.join("recv-id")).unwrap();
        let recv_fp = recv_identity.fingerprint().to_string();

        let recv_token = new_cancel_token();
        let recv_task = tokio::spawn(async move {
            serve_once_with(recv_dir, port, &recv_identity, &recv_token, &None, &None).await
        });
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;

        let stats = send_files_with(
            std::slice::from_ref(&src_file),
            &format!("127.0.0.1:{port}"),
            &send_identity,
            Some(&recv_fp),
            crate::protocol::CHUNK_SIZE,
            &new_cancel_token(),
            &None,
            "tester",
        )
        .await
        .unwrap();
        assert_eq!(stats.peer_fingerprint, recv_fp);
        assert_eq!(stats.files, 1);
        assert_eq!(stats.bytes_sent, data.len() as u64);

        recv_task.await.unwrap().unwrap();
        let got = tokio::fs::read(base.join("recv").join("small.bin"))
            .await
            .unwrap();
        assert_eq!(got, data);
        let _ = tokio::fs::remove_dir_all(&base).await;
    }

    #[tokio::test]
    async fn wrong_pin_rejected_by_handshake() {
        let base = std::env::temp_dir().join(format!("et-wrongpin-test-{}", std::process::id()));
        let src_dir = base.join("src");
        let recv_dir = base.join("recv");
        tokio::fs::create_dir_all(&src_dir).await.unwrap();
        tokio::fs::create_dir_all(&recv_dir).await.unwrap();
        let src_file = src_dir.join("small.bin");
        tokio::fs::write(&src_file, vec![5u8; 1024]).await.unwrap();

        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let send_identity = Identity::load_or_create(&base.join("send-id")).unwrap();
        let recv_identity = Identity::load_or_create(&base.join("recv-id")).unwrap();
        let other_identity = Identity::load_or_create(&base.join("other-id")).unwrap();
        let wrong_fp = other_identity.fingerprint().to_string();

        let recv_token = new_cancel_token();
        let recv_task = tokio::spawn(async move {
            serve_once_with(recv_dir, port, &recv_identity, &recv_token, &None, &None).await
        });
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;

        let err = send_files_with(
            std::slice::from_ref(&src_file),
            &format!("127.0.0.1:{port}"),
            &send_identity,
            Some(&wrong_fp),
            crate::protocol::CHUNK_SIZE,
            &new_cancel_token(),
            &None,
            "tester",
        )
        .await
        .unwrap_err();
        let msg = format!("{err:#}").to_lowercase();
        assert!(
            msg.contains("pinned")
                || msg.contains("certificate")
                || msg.contains("tls")
                || msg.contains("handshake"),
            "expected pin/handshake rejection, got: {err:#}"
        );

        let recv_err = recv_task.await.unwrap().unwrap_err();
        assert!(!format!("{recv_err:#}").is_empty());
        assert!(
            !base.join("recv").join("small.et-partial").exists(),
            "no partial may be created when the pin rejects the handshake"
        );
        assert!(
            !base.join("recv").join("small.bin").exists(),
            "no final file may appear when the pin rejects the handshake"
        );
        let _ = tokio::fs::remove_dir_all(&base).await;
    }

    #[tokio::test]
    async fn prepare_gate_sees_authenticated_fp_not_manifest_spoof() {
        let base = std::env::temp_dir().join(format!("et-spoof-test-{}", std::process::id()));
        let src_dir = base.join("src");
        let recv_dir = base.join("recv");
        tokio::fs::create_dir_all(&src_dir).await.unwrap();
        tokio::fs::create_dir_all(&recv_dir).await.unwrap();
        let src_file = src_dir.join("small.bin");
        tokio::fs::write(&src_file, vec![4u8; 2048]).await.unwrap();

        let authentic = Identity::load_or_create(&base.join("auth-id")).unwrap();
        let authentic_fp = authentic.fingerprint().to_string();

        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let observed: Arc<StdMutex<Option<(String, String)>>> = Arc::new(StdMutex::new(None));
        let observed2 = observed.clone();
        let prepare: Option<PrepareCallback> = Some(Arc::new(move |req| {
            *observed2.lock().unwrap() = Some((req.peer.clone(), req.sender_fingerprint.clone()));
            false // reject: we only need the gate's view of identity
        }));

        let authentic_for_server = authentic_fp.clone();
        let recv_token = new_cancel_token();
        let server_task = tokio::spawn(async move {
            let (tcp, peer) = listener.accept().await.unwrap();
            let meta = ConnMeta {
                peer_label: peer.to_string(),
                sender_fingerprint: authentic_for_server,
                via: "lan".to_string(),
            };
            let boxed: BoxedStream = Box::pin(tcp);
            serve_stream(boxed, meta, recv_dir, &recv_token, &None, &prepare).await
        });

        // Raw client that lies about sender_fingerprint in the manifest.
        let mut client = TcpStream::connect(format!("127.0.0.1:{port}"))
            .await
            .unwrap();
        let entry = build_entry(&src_file, crate::protocol::CHUNK_SIZE)
            .await
            .unwrap();
        let manifest = Manifest {
            transfer_id: "spoof-tid".to_string(),
            chunk_size: crate::protocol::CHUNK_SIZE,
            files: vec![entry],
            sender_alias: "mallory".to_string(),
            sender_fingerprint: "spoofed-fp".to_string(),
        };
        write_msg(&mut client, &manifest).await.unwrap();
        let resp_bytes = read_msg(&mut client).await.unwrap();
        let resp: PrepareResponse = serde_json::from_slice(&resp_bytes).unwrap();
        assert!(!resp.accept);

        let recv_err = server_task.await.unwrap().unwrap_err();
        assert!(
            format!("{recv_err:#}").contains("rejected"),
            "expected receiver rejection, got: {recv_err:#}"
        );

        let (peer_label, gate_fp) = observed
            .lock()
            .unwrap()
            .clone()
            .expect("prepare gate must have run");
        assert_eq!(gate_fp, authentic_fp);
        assert_ne!(gate_fp, "spoofed-fp");
        assert!(peer_label.contains("127.0.0.1"), "peer label: {peer_label}");
        assert!(
            !base.join("recv").join("small.et-partial").exists(),
            "no partial may be created when rejected at prepare"
        );
        let _ = tokio::fs::remove_dir_all(&base).await;
    }

    type FakeRooms = Arc<
        StdMutex<
            HashMap<
                String,
                Vec<(
                    String,
                    tokio::sync::mpsc::UnboundedSender<serde_json::Value>,
                )>,
            >,
        >,
    >;

    /// Minimal in-test signaling server implementing the pinned wire
    /// contract (challenge/register, create/join room, relay with
    /// `from`). Returns the full `ws://…/v1/ws` endpoint.
    async fn fake_signaling_server() -> String {
        use futures_util::{SinkExt as _, StreamExt as _};
        use tokio_tungstenite::tungstenite::protocol::Message as WsMessage;

        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let rooms: FakeRooms = Arc::new(StdMutex::new(HashMap::new()));
        tokio::spawn(async move {
            let mut counter = 0u32;
            while let Ok((tcp, _)) = listener.accept().await {
                counter += 1;
                let nonce = format!("test-nonce-{counter}");
                let rooms = rooms.clone();
                tokio::spawn(async move {
                    let ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
                    let (mut ws_write, mut ws_read) = ws.split();
                    let (out_tx, mut out_rx) =
                        tokio::sync::mpsc::unbounded_channel::<serde_json::Value>();
                    tokio::spawn(async move {
                        while let Some(v) = out_rx.recv().await {
                            if ws_write.send(WsMessage::text(v.to_string())).await.is_err() {
                                break;
                            }
                        }
                    });
                    let _ = out_tx.send(serde_json::json!({"type":"challenge","nonce":nonce}));
                    let mut my_device_id = String::new();
                    while let Some(Ok(msg)) = ws_read.next().await {
                        let WsMessage::Text(text) = msg else {
                            continue;
                        };
                        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
                            continue;
                        };
                        match v["type"].as_str().unwrap_or("") {
                            "register" => {
                                my_device_id = v["device_id"].as_str().unwrap_or("").to_string();
                                let _ = out_tx.send(serde_json::json!({
                                    "type": "registered", "device_id": my_device_id,
                                }));
                            }
                            "create-room" => {
                                let room = v["room_id"].as_str().unwrap_or("").to_string();
                                rooms
                                    .lock()
                                    .unwrap()
                                    .entry(room.clone())
                                    .or_default()
                                    .push((my_device_id.clone(), out_tx.clone()));
                                let _ = out_tx.send(serde_json::json!({
                                    "type": "room-created", "room_id": room,
                                }));
                            }
                            "join-room" => {
                                let room = v["room_id"].as_str().unwrap_or("").to_string();
                                // Bare notification like the real server:
                                // no peer device_id — clients learn it
                                // from relay traffic (hello/`from`).
                                let peer_notifications: Vec<
                                    tokio::sync::mpsc::UnboundedSender<serde_json::Value>,
                                > = {
                                    let mut map = rooms.lock().unwrap();
                                    let members = map.entry(room.clone()).or_default();
                                    members.push((my_device_id.clone(), out_tx.clone()));
                                    if members.len() >= 2 {
                                        vec![members[0].1.clone(), out_tx.clone()]
                                    } else {
                                        Vec::new()
                                    }
                                };
                                for tx in peer_notifications {
                                    let _ = tx.send(serde_json::json!({
                                        "type": "room-peer-joined",
                                        "room_id": room,
                                    }));
                                }
                            }
                            "relay" => {
                                let room = v["room_id"].as_str().unwrap_or("").to_string();
                                let targets: Vec<_> = rooms
                                    .lock()
                                    .unwrap()
                                    .get(&room)
                                    .map(|members| {
                                        members
                                            .iter()
                                            .filter(|(device_id, _)| *device_id != my_device_id)
                                            .map(|(_, tx)| tx.clone())
                                            .collect()
                                    })
                                    .unwrap_or_default();
                                for tx in targets {
                                    let _ = tx.send(serde_json::json!({
                                        "type": "relay",
                                        "room_id": room,
                                        "from": my_device_id,
                                        "data": v["data"],
                                    }));
                                }
                            }
                            _ => {}
                        }
                    }
                });
            }
        });
        format!("ws://127.0.0.1:{port}/v1/ws")
    }

    #[tokio::test]
    async fn wan_loopback_end_to_end() {
        let base = std::env::temp_dir().join(format!("et-wan-test-{}", std::process::id()));
        let src_dir = base.join("src");
        let recv_dir = base.join("recv");
        tokio::fs::create_dir_all(&src_dir).await.unwrap();
        tokio::fs::create_dir_all(&recv_dir).await.unwrap();
        let data: Vec<u8> = (0..1_000_003u32).map(|i| (i % 251) as u8).collect();
        let src_file = src_dir.join("wan.bin");
        tokio::fs::write(&src_file, &data).await.unwrap();

        let url = fake_signaling_server().await;
        let send_identity = Identity::load_or_create(&base.join("send-id")).unwrap();
        let recv_identity = Identity::load_or_create(&base.join("recv-id")).unwrap();
        let recv_fp = recv_identity.fingerprint().to_string();
        let sender_fp = send_identity.fingerprint().to_string();
        let (room, secret) = new_room_secret();

        let captured: Arc<StdMutex<Option<(String, String, String)>>> =
            Arc::new(StdMutex::new(None));
        let captured2 = captured.clone();
        let prepare: Option<PrepareCallback> = Some(Arc::new(move |req| {
            *captured2.lock().unwrap() = Some((
                req.via.clone(),
                req.peer.clone(),
                req.sender_fingerprint.clone(),
            ));
            true
        }));
        let recv_token = new_cancel_token();
        let recv_room = room;
        let recv_secret = secret;
        let recv_url = url.clone();
        let recv_task = tokio::spawn(async move {
            serve_wan_once(
                recv_dir,
                &recv_url,
                &recv_room,
                &recv_secret,
                &recv_identity,
                "desktop",
                "Receiver",
                &recv_token,
                &None,
                &prepare,
            )
            .await
        });
        // Let the host register + create the room before the joiner joins.
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;

        let stats = send_files_wan(
            std::slice::from_ref(&src_file),
            &url,
            &room,
            &secret,
            &send_identity,
            "desktop",
            "Sender",
            Some(&recv_fp),
            crate::protocol::CHUNK_SIZE,
            &new_cancel_token(),
            &None,
        )
        .await
        .unwrap();
        assert_eq!(stats.peer_fingerprint, recv_fp);
        assert_eq!(stats.bytes_sent, data.len() as u64);

        recv_task.await.unwrap().unwrap();
        let got = tokio::fs::read(base.join("recv").join("wan.bin"))
            .await
            .unwrap();
        assert_eq!(got, data);

        let (via, peer, gate_fp) = captured
            .lock()
            .unwrap()
            .clone()
            .expect("prepare gate must have run over WAN");
        assert_eq!(via, "wan");
        assert!(peer.starts_with("wan:"), "peer label: {peer}");
        assert_eq!(gate_fp, sender_fp);
        let _ = tokio::fs::remove_dir_all(&base).await;
    }

    #[test]
    fn room_secret_generation_and_hex() {
        assert_eq!(room_id_hex(&[0xab, 0x0c, 0x00, 0xff]), "ab0c00ff");
        assert_eq!(room_id_hex(&[]), "");
        let (room1, secret1) = new_room_secret();
        let (room2, secret2) = new_room_secret();
        assert_eq!(room1.len(), 16);
        assert_eq!(secret1.len(), 16);
        assert_ne!(room1, room2);
        assert_ne!(secret1, secret2);
        assert_ne!(room1, secret1);
        assert_eq!(room_id_hex(&room1).len(), 32);
        assert!(room_id_hex(&room1)
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    }

    /// Direct-aware receiver offers survive the split status/rest read:
    /// an address offer yields its JSON payload, a tunnel-only offer
    /// yields `None`.
    #[cfg(feature = "direct-iroh")]
    #[tokio::test]
    async fn direct_offer_roundtrip_address_and_tunnel() {
        let (mut peer, mut us) = tokio::io::duplex(4096);
        write_direct_offer(&mut peer, Some(b"addr-json"))
            .await
            .unwrap();
        let wait = wait_for_direct_offer(&mut us, std::time::Duration::from_secs(5))
            .await
            .unwrap();
        match wait {
            DirectOfferWait::Offered(Some(bytes)) => assert_eq!(bytes, b"addr-json"),
            _ => panic!("expected Offered(Some(addr-json))"),
        }

        let (mut peer, mut us) = tokio::io::duplex(4096);
        write_direct_offer(&mut peer, None).await.unwrap();
        let wait = wait_for_direct_offer(&mut us, std::time::Duration::from_secs(5))
            .await
            .unwrap();
        match wait {
            DirectOfferWait::Offered(None) => {}
            _ => panic!("expected Offered(None) for a tunnel-only offer"),
        }
    }

    /// Regression for the Gate-5/firewall failure (direct sender vs
    /// tunnel-only receiver): the tunnel-only peer writes nothing and
    /// is blocked reading the manifest, so the bounded status wait
    /// times out having consumed no byte, and the sender's manifest
    /// framing still arrives byte-aligned at the peer.
    #[cfg(feature = "direct-iroh")]
    #[tokio::test]
    async fn direct_offer_timeout_leaves_stream_aligned_for_manifest() {
        let (mut peer, mut us) = tokio::io::duplex(4096);
        // Peer is silent, exactly like `serve_wan_once` in `serve_stream`.
        let wait = wait_for_direct_offer(&mut us, std::time::Duration::from_millis(100))
            .await
            .unwrap();
        assert!(
            matches!(wait, DirectOfferWait::NoOffer),
            "silent peer must take the NoOffer (tunnel fallback) path"
        );
        // Fallback begins manifest framing on the same stream: the peer
        // reading via `read_msg` must see it intact (no byte consumed
        // by the timed-out status read, no decision byte written).
        write_msg(&mut us, &serde_json::json!({"transfer_id": "t-1"}))
            .await
            .unwrap();
        let bytes = read_msg(&mut peer).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["transfer_id"], "t-1");
    }
}
