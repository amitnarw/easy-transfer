//! LAN transfer engine (P0 own-mode framing over TCP).
//!
//! Flow: manifest → bitmap reply → missing chunks only → finish+verify.
//! TLS 1.3, mDNS, LocalSend-v2 compat and QUIC/WebRTC transports slot in
//! behind this same manifest/bitmap logic in P1–P3 (docs/protocol.md).
//! P0 deliberately uses plain TCP so the resume+speed gate is measurable
//! without platform plumbing.

use crate::protocol::{
    chunk_count, chunk_len, Ack, ChunkHeader, FileEntry, Manifest, PrepareResponse,
};
use crate::store::Bitmap;
use anyhow::Context;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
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
    /// Sender socket address ("ip:port").
    pub peer: String,
    pub sender_alias: String,
    pub sender_fingerprint: String,
    pub transfer_id: String,
    pub files: Vec<PrepareFileInfo>,
}

/// Blocking decision callback: return true to accept the transfer.
/// Called on the receiver thread; embedders typically show UI and wait
/// (with a timeout that defaults to reject). `None` = auto-accept (CLI).
pub type PrepareCallback = Arc<dyn Fn(PrepareRequest) -> bool + Send + Sync + 'static>;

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

async fn handle_conn(
    mut stream: TcpStream,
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
            peer: stream
                .peer_addr()
                .map(|a| a.to_string())
                .unwrap_or_default(),
            sender_alias: manifest.sender_alias.clone(),
            sender_fingerprint: manifest.sender_fingerprint.clone(),
            transfer_id: manifest.transfer_id.clone(),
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
            // Resume: trust sidecar for this transferId spike. P1 binds
            // bitmap validity to transferId + size + chunk hashes.
            Bitmap::load(&bitmap_path, n).unwrap_or_else(|_| Bitmap::new(n))
        } else {
            Bitmap::new(n)
        };
        // Preallocate partial file to full size.
        if !partial_path.exists() {
            tokio::fs::write(&partial_path, b"") .await?;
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
        session_id: "p0-session".into(),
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
        let hdr_bytes = read_msg(&mut stream).await?;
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
        stream.read_exact(&mut payload).await?;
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

/// Run the receiver loop until killed. Ctrl-C / kill is safe: partials
/// and bitmaps persist for the next `serve` + `send` resume.
pub async fn serve(dir: PathBuf, port: u16) -> anyhow::Result<()> {
    serve_with(dir, port, &new_cancel_token(), &None, &None).await
}

/// [`serve`] with progress reporting, cooperative cancellation, and an
/// optional receive-confirmation callback (`None` = auto-accept).
#[allow(clippy::too_many_arguments)]
pub async fn serve_with(
    dir: PathBuf,
    port: u16,
    cancel: &CancelToken,
    progress: &Option<ProgressCallback>,
    prepare: &Option<PrepareCallback>,
) -> anyhow::Result<()> {
    tokio::fs::create_dir_all(&dir).await?;
    let listener = TcpListener::bind(("0.0.0.0", port)).await?;
    eprintln!("[easy-transfer] listening on 0.0.0.0:{port}  save-dir={}", dir.display());
    loop {
        let (stream, peer) = listener.accept().await?;
        eprintln!("[easy-transfer] connection from {peer}");
        let d = dir.clone();
        let c = cancel.clone();
        let p = progress.clone();
        let prep = prepare.clone();
        tokio::spawn(async move {
            match handle_conn(stream, d, &c, &p, &prep).await {
                Ok(()) => eprintln!("[easy-transfer] transfer complete"),
                Err(e) => eprintln!("[easy-transfer] transfer interrupted: {e:#} (resume by re-running send)"),
            }
        });
    }
}

/// Like [`serve`], but handle exactly one connection, then return.
/// Lets embedders (Android foreground service) loop themselves and
/// react after each completed/interrupted transfer (save-to-SAF, notify).
pub async fn serve_once(dir: PathBuf, port: u16) -> anyhow::Result<()> {
    serve_once_with(dir, port, &new_cancel_token(), &None, &None).await
}

/// [`serve_once`] with progress reporting, cooperative cancellation, and
/// an optional receive-confirmation callback (`None` = auto-accept).
#[allow(clippy::too_many_arguments)]
pub async fn serve_once_with(
    dir: PathBuf,
    port: u16,
    cancel: &CancelToken,
    progress: &Option<ProgressCallback>,
    prepare: &Option<PrepareCallback>,
) -> anyhow::Result<()> {
    tokio::fs::create_dir_all(&dir).await?;
    let listener = TcpListener::bind(("0.0.0.0", port)).await?;
    eprintln!("[easy-transfer] listening (once) on 0.0.0.0:{port}  save-dir={}", dir.display());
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
    handle_conn(stream, dir, cancel, progress, prepare).await
}

// ---------- client ----------

#[derive(Debug, Default)]
pub struct SendStats {
    pub bytes_sent: u64,
    pub chunks_sent: u64,
    pub chunks_skipped_resume: u64,
    pub files: usize,
}

/// Send one or more files to a peer (`ip:port`, default port 53317).
///
/// Resume: asks the receiver for its bitmaps and sends only missing
/// chunks — re-transfer after a 60% kill should be <2 s of data.
pub async fn send_files(paths: &[PathBuf], peer: &str, chunk_size: u64) -> anyhow::Result<SendStats> {
    send_files_with(paths, peer, chunk_size, &new_cancel_token(), &None, "", String::new()).await
}

/// [`send_files`] with progress reporting, cooperative cancellation, and
/// sender identity for the receiver's confirmation prompt / trust store.
#[allow(clippy::too_many_arguments)]
pub async fn send_files_with(
    paths: &[PathBuf],
    peer: &str,
    chunk_size: u64,
    cancel: &CancelToken,
    progress: &Option<ProgressCallback>,
    sender_alias: &str,
    sender_fingerprint: String,
) -> anyhow::Result<SendStats> {
    anyhow::ensure!(!paths.is_empty(), "nothing to send");
    let mut entries = Vec::new();
    for p in paths {
        entries.push(build_entry(p, chunk_size).await?);
    }
    let manifest = Manifest {
        transfer_id: format!("{}-{}", std::process::id(), std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs()),
        chunk_size,
        files: entries.clone(),
        sender_alias: sender_alias.to_string(),
        sender_fingerprint,
    };

    let mut stream = TcpStream::connect(peer)
        .await
        .with_context(|| format!("connecting to {peer} (is `serve` running there?)"))?;
    stream.set_nodelay(true).ok();
    write_msg(&mut stream, &manifest).await?;

    let resp_bytes = read_msg(&mut stream).await?;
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
            write_msg(&mut stream, &hdr).await?;
            stream.write_all(&payload).await?;
            stats.bytes_sent += len;
            stats.chunks_sent += 1;
            if stats.chunks_sent % 64 == 0 {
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

    write_msg(
        &mut stream,
        &ChunkHeader {
            file_id: FINISH_ID.into(),
            index: 0,
            len: 0,
            hash: String::new(),
        },
    )
    .await?;
    let ack_bytes = read_msg(&mut stream).await?;
    let ack: Ack = serde_json::from_slice(&ack_bytes)?;
    anyhow::ensure!(ack.ok, "receiver reported failure: {}", ack.message);
    Ok(stats)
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

        let recv_token = new_cancel_token();
        let recv_task = tokio::spawn(async move {
            serve_once_with(recv_dir, port, &recv_token, &None, &None).await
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
            crate::protocol::CHUNK_SIZE,
            &cancel,
            &progress,
            "",
            String::new(),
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
        assert!(
            format!("{recv_err:#}").contains("unexpected end of file")
                || format!("{recv_err:#}").contains("early eof")
                || format!("{recv_err:#}").contains("failed to fill whole buffer"),
            "expected EOF interruption, got: {recv_err:#}"
        );

        let snapshots = seen.lock().unwrap();
        assert!(
            snapshots
                .iter()
                .any(|p| p.phase == ProgressPhase::Sending
                    && p.bytes_total == 16 * 1024 * 1024),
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
        tokio::fs::write(&src_file, vec![3u8; 1024 * 1024]).await.unwrap();

        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let prepare: Option<PrepareCallback> = Some(Arc::new(|req| {
            assert_eq!(req.files.len(), 1);
            assert_eq!(req.files[0].name, "small.bin");
            assert_eq!(req.sender_fingerprint, "test-fp");
            false // reject
        }));
        let recv_token = new_cancel_token();
        let recv_task = tokio::spawn(async move {
            serve_once_with(recv_dir, port, &recv_token, &None, &prepare).await
        });
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;

        let err = send_files_with(
            std::slice::from_ref(&src_file),
            &format!("127.0.0.1:{port}"),
            crate::protocol::CHUNK_SIZE,
            &new_cancel_token(),
            &None,
            "tester",
            "test-fp".to_string(),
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
}
