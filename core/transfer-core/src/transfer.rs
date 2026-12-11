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
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const FINISH_ID: &str = "__FINISH__";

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

async fn handle_conn(mut stream: TcpStream, dir: PathBuf) -> anyhow::Result<()> {
    let manifest_bytes = read_msg(&mut stream).await?;
    let manifest: Manifest = serde_json::from_slice(&manifest_bytes)?;
    anyhow::ensure!(manifest.chunk_size > 0, "chunk_size must be > 0");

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

    // Chunk frames until FINISH.
    loop {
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
    tokio::fs::create_dir_all(&dir).await?;
    let listener = TcpListener::bind(("0.0.0.0", port)).await?;
    eprintln!("[easy-transfer] listening on 0.0.0.0:{port}  save-dir={}", dir.display());
    loop {
        let (stream, peer) = listener.accept().await?;
        eprintln!("[easy-transfer] connection from {peer}");
        let d = dir.clone();
        tokio::spawn(async move {
            match handle_conn(stream, d).await {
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
    tokio::fs::create_dir_all(&dir).await?;
    let listener = TcpListener::bind(("0.0.0.0", port)).await?;
    eprintln!("[easy-transfer] listening (once) on 0.0.0.0:{port}  save-dir={}", dir.display());
    let (stream, peer) = listener.accept().await?;
    eprintln!("[easy-transfer] connection from {peer}");
    handle_conn(stream, dir).await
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
    };

    let mut stream = TcpStream::connect(peer)
        .await
        .with_context(|| format!("connecting to {peer} (is `serve` running there?)"))?;
    stream.set_nodelay(true).ok();
    write_msg(&mut stream, &manifest).await?;

    let resp_bytes = read_msg(&mut stream).await?;
    let resp: PrepareResponse = serde_json::from_slice(&resp_bytes)?;
    anyhow::ensure!(resp.accept, "receiver rejected transfer");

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
