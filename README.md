# EasyTransfer

Send any file, any size, to any device — same Wi-Fi or not. If it drops, it resumes. If it's a TV, it works with the remote.

**One Rust engine** (discovery · protocol · chunking · resume · hashing · crypto)
linked in-process into **Kotlin/Compose** (Android, Android TV, later iOS)
and **Tauri + React** (Windows, macOS, Linux). Headless CLI included.

> New here? Read `docs/00-overview.md`, then `docs/03-gap-and-positioning.md`.
> Full research: `docs/` (landscape, pain points, network ladder, architecture,
> protocol, platform constraints, stack decision, SFTTV + torrent analyses,
> performance, roadmap, risks, sources).

## Status

- [x] Research complete → `docs/`
- [x] **P0 spike (loopback-verified 2026-12-11):** Rust CLI transfer +
      resume works — 512 MB file killed mid-transfer, resumed with
      25/128 chunks skipped, BLAKE3 hash identical both ends.
- [ ] **P0 gate (real LAN):** ≥85% of `iperf3`, 20 GB file, two machines
- [ ] P1 — Android + Android TV (Compose + `androidx.tv`)
- [ ] P2 — Windows GUI (Tauri)
- [ ] P3 — WAN (signaling + Cloudflare TURN, SPAKE2 pairing)
- [ ] P4 — Browser receiver + 1→N swarm mode
- [ ] P5 — iOS (Compose Multiplatform)

## Prerequisites (P0)

- Rust toolchain: https://rustup.rs (`winget install Rustlang.Rustup` on Windows)
- For the benchmark gate: `iperf3` on both machines

## P0 CLI (headless engine — no UI needed)

```powershell
# receiver (Windows, for example):
cargo run -p transfer-cli -- serve --dir D:\incoming --port 53317

# sender:
cargo run -p transfer-cli -- send .\movie.mkv --to 192.168.1.42:53317
```

Resume proof: start a large transfer, `kill` the receiver mid-transfer
(e.g. Ctrl-C / `Stop-Process`), restart `serve`, re-run `send` — only
missing chunks are re-sent; final file hash must match.

Verify speed against `iperf3 -c <receiver-ip>` from the sender.

## Layout

```
core/transfer-core   engine library (protocol, store, discovery, transfer)
core/transfer-cli    headless binary (P0 test vehicle + conformance reference)
core/transfer-ffi    UniFFI surface → Kotlin (P1)
apps/android         Kotlin + Jetpack Compose + androidx.tv (P1)
apps/desktop         Tauri 2 + React + TypeScript (P2)
server/signaling     WAN pairing only — never touches file bytes (P3)
web/receiver         Browser receiver (P4)
docs/                all research + protocol spec (docs/protocol.md)
```

## Free services ($0/month target)

Cloudflare STUN (unlimited) · Cloudflare Realtime TURN (1,000 GB egress/mo
free) · Cloudflare Worker + Durable Objects signaling (free tier) ·
GitHub Releases distribution. Details: `docs/04-network-paths.md`.

## Differentiators vs incumbents

| | EasyTransfer | LocalSend | SFTTV |
|---|---|---|---|
| Resume after drop | ✅ chunk bitmap | ❌ open issues | ❌ |
| Android TV (remote + QR) | ✅ first-class | ❌ broken (8+ bugs) | partial, flaky |
| WAN (no same Wi-Fi) | ✅ P2P + TURN | ❌ in progress | ❌ LAN only |
| Folders | ✅ native tree | ✅ | ❌ files only |
| Ads/accounts | none | none | ads + IAP |
