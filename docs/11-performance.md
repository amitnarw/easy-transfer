# 11 — Performance: where speed actually comes from

User requirement: "super fast". At gigabit LAN (125 MB/s ceiling) every
modern runtime ties; differences appear above 2.5 GbE / small-file storms
/ lossy Wi-Fi. Ranked by real impact:

| Bottleneck | Impact | Fix |
|---|---|---|
| Wi-Fi link rate / airtime | dominant (40–110 MB/s typical) | Wi-Fi 6, 5 GHz; Android `WifiLock` HIGH_PERF |
| Android power-save/doze | can halve throughput | FGS + wake lock |
| Base64 + JS bridge (RN) | 2–4× loss | no JS in data path (Rust engine) |
| Small writes / fsync per chunk | 2–5× loss | 1–4 MB buffers, batched checkpoints, preallocate |
| Hashing on UI thread | stalls pipeline | worker thread; BLAKE3 SIMD 3–7 GB/s |
| TLS record size | 5–15% | 16 KB+ records, AES-GCM hardware |
| TCP windows / Nagle | 10–30% on high RTT | `TCP_NODELAY`, 1–4 MB socket buffers |
| Userspace copies | matters ≥10 GbE | `sendfile` / `TransmitFile` / `copy_file_range` |

## Playbook (concrete)

1. **Baseline first:** `iperf3` phone↔laptop. That number is the ceiling.
   Architecture gate: ≥85% of iperf3 (P0).
2. **Zero-copy send** (`FileChannel.transferTo` / Rust `tokio::io::copy`
   with OS offload where available). Never read into a buffer and write out.
3. **1–4 MB buffers**, 2–4 parallel chunk streams, `TCP_NODELAY`,
   1–4 MB `SO_SNDBUF`/`SO_RCVBUF`.
4. **Hash on workers**, streaming; BLAKE3 (SIMD) or hardware SHA-256
   (ARMv8 crypto ~1–2 GB/s) — never the bottleneck.
5. **TLS 1.3 + AES-GCM** hardware-accelerated.
6. **Preallocate** destination; checkpoint bitmap every ~64 MB, not per chunk.
7. **Android:** FGS + `WifiLock(WIFI_MODE_FULL_HIGH_PERF)` + wake lock.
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
