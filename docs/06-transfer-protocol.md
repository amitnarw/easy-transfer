# 06 — Transfer protocol

## Design goals

Any size (tested to 120 GB class workloads like LocalSend users report),
resumable after kill/reboot/Wi-Fi drop, folders without zip limits,
verifiable integrity, streaming (never whole-file in RAM).

## Manifest

```jsonc
{
  "transferId": "uuid",          // stable across resume sessions
  "chunkSize": 4194304,          // 4 MiB
  "files": [{
    "id": "f1",
    "path": "DCIM/VID_001.mp4",  // relative path; folder = tree in manifest, NOT a zip
    "size": 8589934592,
    "mtime": "2026-12-01T10:00:00Z",
    "blake3": "…",               // whole-file hash
    "chunks": ["…", "…"]         // per-chunk hashes (only the changed-needed subset may be sent)
  }]
}
```

## Flow

1. **Prepare** — sender posts manifest; receiver replies per-file
   **chunk bitmap** (what it already has) if resuming, else all-missing.
2. **Stream** — sender uploads only missing chunks. 2–4 parallel streams.
   1–4 MB buffers. Zero-copy `sendfile`/`TransmitFile` where possible.
3. **Verify** — per-chunk hash, then whole-file BLAKE3.
   (LocalSend v2 compat mode uses SHA-256; own mode uses BLAKE3 —
   3–7 GB/s SIMD, parallelises; hardware SHA-256 is the fallback.)
4. **Persist** — bitmap written to disk after each chunk (batched, e.g.
   every N chunks / 64 MB checkpoint) → survives kill/reboot.
5. **Resume** — new session, same `transferId`, diff bitmaps, continue.
   **Target: <2 s of re-transfer after kill at 60%.**
6. **Finish** — rename partial → final, restore mtimes, report.

## Folders

File tree in manifest. Per-file resume. Correct timestamps. No zip
(FAT/exFAT zip limits and 4 GB issues avoided). Destination filesystem
check: warn if target FS can't hold the file (FAT32 = 4 GB/file ceiling).

## LocalSend v2 interop (compat layer)

Endpoints implemented verbatim (`protocol.md` has the full spec):
`POST /register`, `POST /prepare-upload`, `POST /upload?sessionId&fileId&token`,
`POST /cancel`, `POST /prepare-download`, `GET /download`, `GET /info`.
Discovery `224.0.0.167:53317`, HTTP fallback subnet `/register` sweep.
Fingerprint = SHA-256(cert). Transfers to LocalSend peers are v2
all-or-nothing (no bitmaps); transfers to EasyTransfer peers use the
resume extension. Detect peer capability from `register` response.

## Crypto

- **LAN:** TLS 1.3, on-the-fly self-signed cert, fingerprint carried in QR
  (pin out-of-band; TOFU with confirm-prompt on first pairing).
- **WAN:** session key from QR (128-bit secret) or 4-word code via
  **SPAKE2 PAKE**. Without PAKE a 6-digit code is brute-forceable by the
  relay in ms and the relay can MITM. croc gets this right.
- **Identity:** Ed25519 device keypair; trust store; trusted devices
  auto-accept (essential for TV).
- Hash-for-verification is separate from transport encryption.

## Performance techniques (see also `11-performance.md`)

Disable Nagle, 1–4 MB socket buffers, 2–4 parallel chunk streams,
optional zstd only for compressible payloads, `FLAG_KEEP_SCREEN_ON` /
wake locks, never hash on UI thread, preallocate destination file,
no fsync per chunk.

## Swarm mode (phase 3, optional)

1→N: receivers exchange bitmaps and fetch missing chunks peer-to-peer
(torrent-style rarest-first). One upload seeds N receivers. Reuses the
chunk/bitmap layer; no BitTorrent wire protocol (see
`10-torrent-analysis.md`).
