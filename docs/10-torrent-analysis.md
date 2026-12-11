# 10 — Torrent analysis

Question: "what if we use something like torrent for transferring files?"

## Verdict

**Steal torrent's ideas. Don't use torrent's protocol.**

## Head-to-head (1 sender → 1 receiver)

| Factor | BitTorrent | Direct TCP/QUIC | Winner |
|---|---|---|---|
| Time to first byte | 1–30 s (DHT bootstrap, tracker, handshake, metadata fetch) | <100 ms | Direct |
| Block size | 16 KB pieces (protocol unit) | 1–4 MB chunks | Direct |
| Two peers only | no benefit, pure overhead | ideal | Direct |
| LAN throughput | ~30–60% of TCP | line rate | Direct |
| Resume | ✅ excellent (piece hashes + bitmap) | we build it | Torrent idea |
| NAT traversal | ❌ mostly needs inbound; both-behind-NAT fails | STUN/TURN works | Direct |
| Encryption | MSE is obfuscation, not authenticated | TLS 1.3 / Noise / PAKE | Direct |
| Mobile battery | heavy (DHT, peer churn) | light | Direct |
| ISP/corporate | often throttled/blocked | rarely | Direct |
| Store optics | "why does a file app use BitTorrent?" | neutral | Direct |

## What to borrow

1. **Piece-level hashes** — in design (per-chunk BLAKE3/SHA-256).
   **Done for 1→1 (2026-12-11):** per-chunk BLAKE3 hashes in manifest,
   verified pre-write.
2. **Resume by bitmap** — same idea, simpler.
   **Done for 1→1 (2026-12-11):** proven on 512 MB and 10 GB loopback
   transfers (chunks skipped on resume, final BLAKE3 identical).
3. **Rarest-first fetching** — only for swarm mode.
   **Still P4 future (2026-12-11):** no rarest-first/peer-exchange code;
   browser/swarm remain future work. Verdict above intact.

## The good idea inside the question: Swarm Mode (phase 3)

1→N sending (one 20 GB file to three TVs): upload once, receivers seed
each other. Genuinely novel in this category; reuses chunk/bitmap layer.
Not a reason to adopt the BitTorrent wire protocol.

## If a real torrent stack were wanted (rejected)

- Rust: `librqbit` / `ikatson/rqbit` (2k★)
- Go: `anacrolix/torrent` (6.1k★)
- Kotlin/JVM: no mature library — another strike.
