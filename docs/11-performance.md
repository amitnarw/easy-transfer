# 11 — Performance: where speed actually comes from

User requirement: "super fast". At gigabit LAN (125 MB/s ceiling) every
modern runtime ties; differences appear above 2.5 GbE / small-file storms
/ lossy Wi-Fi. Ranked by real impact:

> **Status (2026-12-11):** the P0 gate (≥85% of `iperf3`, 20 GB file, two
> machines) is still OPEN. Provisional number: 40.2 MB/s sender-reported
> on a single machine over loopback, including the whole-file hash
> pre-pass — same-disk loopback, **not** an `iperf3` ratio. ~20 MB/s was
> observed PC↔phone over Wi-Fi. BLAKE3 is never the bottleneck at these
> rates; the hash pre-pass, per-chunk persistence, and extra copies are.
>
> **Status (2026-12-13):** The P0 real-LAN gate (second computer,
> ≥85% of `iperf3`, 20 GB) is still OPEN/hardware-blocked — the
> loopback and Wi-Fi numbers above are not substitutes for it. New
> data point: Wi-Fi longevity PASS — 4 GiB in 361 s (≈11.9 MB/s),
> hash-identical (P3 Phase 3, iroh direct gates 1–3 PASS; M1+M2
> mobile direct PASS; Gate 5 PC substitute legs PASS, formal firewall
> leg manual/open). Mobile testing is CLOSED by user decision
> 2026-12-13 (Gate 4 ≥8/10 and 2 GB-over-mobile waived; Wi-Fi only;
> free-only) — the incomplete 512 MB mobile longevity attempt (stall
> guard + bitmap worked; do-not-resume on mobile) is not a throughput
> claim. LAN TLS landed 2026-12-12 (Phase 0), superseding the
> "no TLS" notes dated 2026-12-11 below; the per-chunk-persist /
> double-hash / no-zero-copy design notes otherwise stand.

| Bottleneck | Impact | Fix |
|---|---|---|
| Wi-Fi link rate / airtime | dominant (design estimate 40–110 MB/s typical; measured 2026-12-11: 40.2 MB/s same-disk loopback incl. hash pre-pass, ~20 MB/s PC↔phone Wi-Fi) | Wi-Fi 6, 5 GHz; Android `WifiLock` HIGH_PERF |
| Android power-save/doze | can halve throughput | FGS + wake lock (implemented/verified 2026-12-11, see playbook #7) |
| Base64 + JS bridge (RN) | 2–4× loss | no JS in data path (Rust engine) |
| Small writes / fsync per chunk | 2–5× loss (design estimate; current code is the opposite — bitmap.save()+flush()+file reopen per 4 MiB chunk — known top cost to fix, still to quantify on device) | 1–4 MB buffers, batched checkpoints, preallocate |
| Hashing on UI thread | stalls pipeline | worker thread; BLAKE3 SIMD 3–7 GB/s |
| TLS record size | 5–15% | 16 KB+ records, AES-GCM hardware |
| TCP windows / Nagle | 10–30% on high RTT | `TCP_NODELAY`, 1–4 MB socket buffers |
| Userspace copies | matters ≥10 GbE | `sendfile` / `TransmitFile` / `copy_file_range` |

## Playbook (concrete)

1. **Baseline first:** `iperf3` phone↔laptop. That number is the ceiling.
   Architecture gate: ≥85% of iperf3 (P0).
   > Status (2026-12-11): gate still OPEN. Provisional 40.2 MB/s is
   > same-disk single-machine loopback including the hash pre-pass —
   > not an `iperf3` ratio. ~20 MB/s observed PC↔phone over Wi-Fi.
2. **Zero-copy send** (`FileChannel.transferTo` / Rust `tokio::io::copy`
   with OS offload where available). Never read into a buffer and write out.
   > Status (2026-12-11): NOT implemented — no `sendfile` /
   > `copy_file_range`. Actual sender path: whole-file hash pre-pass
   > reading every chunk, then RE-READS and re-hashes each chunk to
   > send. Receiver allocates a `Vec` per chunk, hashes it, seeks/
   > writes/flushes, then re-hashes the whole file at finish. Android
   > adds copies: picked file → cache, staging → SAF folder.
3. **1–4 MB buffers**, 2–4 parallel chunk streams, `TCP_NODELAY`,
   1–4 MB `SO_SNDBUF`/`SO_RCVBUF`.
   > Status (2026-12-11): NOT implemented as stated — single sequential
   > stream of 4 MiB chunks; `TCP_NODELAY` (`set_nodelay`) IS done, but
   > no parallel streams and no 1–4 MB socket-buffer tuning.
4. **Hash on workers**, streaming; BLAKE3 (SIMD) or hardware SHA-256
   (ARMv8 crypto ~1–2 GB/s) — never the bottleneck.
   > Status (2026-12-11): confirmed — BLAKE3 is never the bottleneck at
   > observed rates; the whole-file pre-pass + per-chunk re-hash +
   > per-chunk persist + extra copies are.
5. **TLS 1.3 + AES-GCM** hardware-accelerated.
   > Status (2026-12-11): NOT implemented — plain TCP, no TLS at all.
   > **Status (2026-12-13): superseded** — LAN TLS 1.3 landed
   > 2026-12-12 (P3 Phase 0; see `06-transfer-protocol.md` Crypto).
6. **Preallocate** destination; checkpoint bitmap every ~64 MB, not per chunk.
   > **Corrected (2026-12-11):** preallocate via `set_len` IS done, but
   > checkpointing is the opposite of this item: `bitmap.save()` +
   > flush + file reopen per 4 MiB chunk. Known top cost to fix; the
   > cost on device at large sizes is still to quantify.
7. **Android:** FGS + `WifiLock(WIFI_MODE_FULL_HIGH_PERF)` + wake lock.
   > **Implemented/verified (2026-12-11):** dataSync FGS + high-perf
   > WifiLock + wake lock; PC→phone receive verified with screen off /
   > dozing, hash match.
8. **QUIC (`quinn`)** for lossy Wi-Fi (1–3% loss) — phase 2 transport.
9. **Wi-Fi Aware/Direct** router-free — Android↔Android first.

## Real-world anchors (from research)

- LocalSend 24 MB video: 4.89 s (≈5 MB/s effective incl. handshake on that
  test setup); BIShare claims 40–50 MB/s same-Wi-Fi (Wi-Fi 5) ≈ 1 GB in
  ~25 s. Cloud detour for same 1 GB: ~5 min at 30 Mbps uplink.
- PairDrop (browser WebRTC): same 24 MB took 52.42 s — browser data path
  is the tax, another reason the engine is native Rust.

## Rust specifics

`tokio`, `rustls`, `blake3`, `quinn`, `mdns-sd`; `copy_file_range` /
`sendfile` on Linux/Android, `TransmitFile` on Windows via tokio/rustls
stacks where the API permits; otherwise 4 MB `copy_buf` loops which still
saturate 1 GbE with large headroom.

> Status (2026-12-11): design target, not current reality — no
> `sendfile`/`copy_file_range`/`TransmitFile`, no `rustls`/TLS, no QUIC
> yet; transport is plain TCP, chunks hashed twice on the sender
> (pre-pass + per-chunk re-read) and per-chunk persisted on the
> receiver.
>
> **Status (2026-12-13): superseded in part** — `rustls`/TLS landed
> on LAN in Phase 0 (2026-12-12) and iroh direct is the P3 primary
> (gates 1–3 PASS; Wi-Fi longevity 4 GiB/361 s ≈ 11.9 MB/s,
> hash-identical). No `sendfile`/zero-copy or QUIC claim is made;
> the double-hash + per-chunk-persist costs above were not retired
> by Phase 3.
