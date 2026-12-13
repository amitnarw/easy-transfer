# 06 — Transfer protocol

## Design goals

Any size (tested to 120 GB class workloads like LocalSend users report),
resumable after kill/reboot/Wi-Fi drop, folders without zip limits,
verifiable integrity, streaming (never whole-file in RAM).

## Implementation status (2026-12-11; refreshed 2026-12-13)

**Status (2026-12-13):** P3 Phases 0–2 are done and Phase 3 direct
(iroh, behind the `BoxedStream` seam — see `14-p3-wan-design.md`/
`15-p3-phase3-spike.md`) gates 1–3 PASS (M1+M2 mobile direct PASS;
Gate 5 PC substitute legs PASS, formal firewall leg manual/open;
Wi-Fi longevity PASS — 4 GiB, 361 s, 11.9 MB/s, hash-identical).
Mobile testing is CLOSED by user decision 2026-12-13 (Gate 4 ≥8/10
and 2 GB-over-mobile waived; Wi-Fi only henceforth; free-only, no
Tailscale). P4 browser+swarm and P5 iOS are not started. The wire/
bitmap corrections below remain as written except where a dated note
says otherwise — in particular LAN TLS 1.3/mTLS landed 2026-12-12
(Phase 0), superseding the "plain TCP / no TLS" corrections dated
2026-12-11 (see Crypto).

Implemented today (own-mode, TLS 1.3 framing since 2026-12-12; plain TCP before): manifest exchange,
per-file chunk bitmaps over the wire, missing-chunk-only streaming,
per-chunk + whole-file BLAKE3 verification, partial+bitmap persistence
surviving kill (verified at 512 MB and 10 GB loopback, and 1 GB over
Wi-Fi with cancel→resume), cooperative cancel, progress snapshots,
receiver prepare-confirmation gate (see `protocol.md` §2.2 notes).

Wire reality (2026-12-11): u64 big-endian length-prefixed JSON over
plain TCP. No HTTP layer, no TLS. (**Status (2026-12-13):** LAN TLS
landed 2026-12-12 — see the refresh note above and Crypto.) Discovery is multicast
announce/listen + mDNS (`_easytransfer._tcp`) + UDP subnet sweep
(probe → unicast announce reply). Wire field names are snake_case
(`transfer_id`, `chunk_hashes`, …); the camelCase manifest below is
the design example, not the wire format.

Corrections to the design text below: `transferId` is not a stable
UUID — each send mints a new `pid-seconds` id, and the session id on
the wire is the hardcoded `"p0-session"`. Resume works via on-disk
sidecars, and the receiver trusts the bitmap sidecar unbound to
transferId/size/chunk hashes. Persistence is the opposite of the
"batched every 64 MB" design: the bitmap is saved after EVERY chunk,
with the partial file reopened/seeked/flushed per chunk. The sender
flattens files to `file_name` only (`mtime` sent as `""`, `file_type`
sent as `application/octet-stream`); there is no folder-tree or mtime
restore, and same-basename files collide because file `id` = name.
`set_nodelay` and preallocation via `set_len` ARE done, on a single
sequential stream. Fingerprints are unauthenticated display/trust
strings only (CLI: BLAKE3(alias:port); Android: persisted random
UUID); trusted-device auto-accept trusts that spoofable string.

Not yet implemented (design targets below remain): parallel chunk
streams (single stream today), `sendfile`/zero-copy, batched bitmap
checkpoints (persisted per chunk today), binding bitmap validity to
`transferId`+size+hashes (sidecar trusted today), sender-side folder
trees (CLI sends flat files; receiver already handles nested relative
paths safely), mtime restoration, LocalSend v2 compat, swarm mode. (LAN TLS landed 2026-12-12 — see `14-p3-wan-design.md` Phase 0.)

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

> **Status (2026-12-11):** this example is illustrative/design only. The
> wire format is snake_case (`transfer_id`, `chunk_size`, `chunk_hashes`,
> `file_name`, …) inside u64-BE length-prefixed JSON over plain TCP.
> `transferId` is NOT a stable-across-resume UUID: each send generates a
> `pid-seconds` id, and the wire session id is hardcoded `"p0-session"`.
> Sender reality: files are flattened to `file_name` only, `mtime` is
> sent as `""`, `file_type` as `application/octet-stream`; file `id` is
> the file name, so same-basename files collide.

## Flow

1. **Prepare** — sender posts manifest; receiver replies per-file
   **chunk bitmap** (what it already has) if resuming, else all-missing.
2. **Stream** — sender uploads only missing chunks. 2–4 parallel streams.
   1–4 MB buffers. Zero-copy `sendfile`/`TransmitFile` where possible.
   > Status (2026-12-11): single sequential stream only; no parallel
   > streams, no zero-copy. Sender does a whole-file hash pre-pass, then
   > re-reads and re-hashes each chunk to send it.
3. **Verify** — per-chunk hash, then whole-file BLAKE3.
   (LocalSend v2 compat mode uses SHA-256; own mode uses BLAKE3 —
   3–7 GB/s SIMD, parallelises; hardware SHA-256 is the fallback.)
4. **Persist** — bitmap written to disk after each chunk (batched, e.g.
   every N chunks / 64 MB checkpoint) → survives kill/reboot.
   > **Corrected (2026-12-11):** implemented behaviour is
   > the opposite of "batched" — bitmap saved after EVERY chunk, with
   > file reopen/seek/flush per chunk. Survives kill, at per-chunk cost.
5. **Resume** — new session, same `transferId`, diff bitmaps, continue.
   **Target: <2 s of re-transfer after kill at 60%.**
   > **Corrected (2026-12-11):** no stable `transferId` — a new
   > `pid-seconds` id per send, wire session id hardcoded `"p0-session"`.
   > Resume works via on-disk sidecars; the receiver trusts the bitmap
   > sidecar unbound to transferId/size/chunk hashes.
6. **Finish** — rename partial → final, restore mtimes, report.
   > Status (2026-12-11): rename + whole-file re-hash done; mtime
   > restore NOT implemented (sender sends `mtime: ""`).

## Folders

File tree in manifest. Per-file resume. Correct timestamps. No zip
(FAT/exFAT zip limits and 4 GB issues avoided). Destination filesystem
check: warn if target FS can't hold the file (FAT32 = 4 GB/file ceiling).

> Status (2026-12-11): NOT implemented sender-side — sender flattens
> to `file_name` only (`mtime: ""`, `file_type: application/octet-stream`),
> no tree/mtime restore, and file `id` = name so same-basename files
> collide. Receiver already handles nested relative paths safely.

## LocalSend v2 interop (compat layer)

Endpoints implemented verbatim (`protocol.md` has the full spec):
`POST /register`, `POST /prepare-upload`, `POST /upload?sessionId&fileId&token`,
`POST /cancel`, `POST /prepare-download`, `GET /download`, `GET /info`.
Discovery `224.0.0.167:53317`, HTTP fallback subnet `/register` sweep.
Fingerprint = SHA-256(cert). Transfers to LocalSend peers are v2
all-or-nothing (no bitmaps); transfers to EasyTransfer peers use the
resume extension. Detect peer capability from `register` response.

> **Corrected (2026-12-11): the paragraph above is FALSE as implemented
> — it is a design target only.** There is no HTTP layer at all (hence
> no `/register` etc.): the wire is u64-BE length-prefixed JSON over
> plain TCP. The subnet sweep is a UDP probe → unicast announce reply,
> not an HTTP `/register` sweep. There is no certificate, so
> "Fingerprint = SHA-256(cert)" does not hold (see Crypto below).
> LocalSend v2 interop is not implemented.

## Crypto

> **Corrected (2026-12-11): NONE of this section is implemented.**
> Transport is plain TCP — no TLS 1.3, no self-signed cert, no Ed25519
> device keypair, no SPAKE2. The CLI fingerprint is BLAKE3(alias:port);
> the Android fingerprint is a persisted random UUID. Both are
> unauthenticated display/trust strings only, and trusted-device
> auto-accept trusts that spoofable string. The bullets below remain
> design targets.
>
> **Status (2026-12-13): superseded in part.** LAN TLS 1.3 with
> Ed25519 device identity/cert pinning landed 2026-12-12 (Phase 0;
> see `14-p3-wan-design.md`), so "plain TCP / no TLS / no keypair"
> no longer describes the LAN transport. SPAKE2 PAKE as written
> below is still a design target, not the shipped WAN pairing
> mechanism (Phase 1–2 typed pairing + Phase 3 iroh direct; see
> `14`/`15`).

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

> Status (2026-12-11): `TCP_NODELAY` (`set_nodelay`) done; preallocate
> via `set_len` done; Android FGS + wake/Wi-Fi locks done/verified.
> NOT done: 1–4 MB socket buffers, parallel streams, zstd — single
> sequential 4 MiB-chunk stream today, and the partial file is
> flushed per chunk (see Persist correction above).

## Swarm mode (phase 3, optional)

1→N: receivers exchange bitmaps and fetch missing chunks peer-to-peer
(torrent-style rarest-first). One upload seeds N receivers. Reuses the
chunk/bitmap layer; no BitTorrent wire protocol (see
`10-torrent-analysis.md`).

> **Status (2026-12-13):** 2-receiver logic spike PASS
> (`experiments/browser-probe/swarm/`: source sends each chunk
> exactly once — evens→A, odds→B over loopback TCP — A↔B exchange
> bitmaps and fetch missing chunks peer-to-peer, per-chunk BLAKE3
> verify-before-mark including a corrupted-chunk retry drill, both
> outputs hash-identical). Increment 1 landed same day:
> signaling multi-peer rooms (`"swarm":true` create-room → up to 8
> members, relay optional `to` unicast else broadcast-to-others,
> default 2-member rooms byte-unchanged; 13 server tests) and
> `experiments/browser-probe/swarm2/` proves split-seed + peer fetch
> over the REAL signaling relay (source byte sent once, both
> hash-identical, backward-compat 1:1 browser flow smoke PASS).
> Production integration NOT finished: Rust sender swarm mode
> (N PAKE sessions, bitmap-driven seed assignment), receiver↔receiver
> auth (prototype has none), rarest-first scheduling, relay-egress
> economics all open; the formal 1→3 gate needs TV hardware. The
> 1→1 chunk/bitmap reuse is
> proven (incl. Wi-Fi longevity PASS, 4 GiB/361 s).
