# 08 — Stack decision trail

> **Implementation status (2026-12-11):** Decision below stands, but read
> the matrix/version notes against reality: Android-phone, desktop-GUI
> (first slice, 2026-12-11), and Rust-engine paths are proven. TV is
> plain Compose (no `tv-material`); Windows GUI (discovery, tray,
> installers) shipped 2026-12-11, and
> several "pinned" versions were researched, not adopted — see corrections
> inline.

## Evolution

1. **Initial sketch:** Flutter/Dart (LocalSend-proven) — fast to demo.
2. **User constraint:** React Native/Expo, free services only,
   Android + Windows + TV first.
3. **User constraint:** "super fast" → Kotlin Android? Electron/Tauri?
   Single codebase possible? Torrent? (answered in `10`, `11`).
4. **User choices:** Kotlin Multiplatform ✅, Tauri + React for Windows ✅.
5. **Resolution (this doc):** those two conflict at the engine layer
   (Tauri is Rust, cannot call Kotlin). Chosen: **Path A — one Rust
   engine, Kotlin UI (Android/TV/iOS later), React UI (desktop).**

## Options matrix (Dec 2026 state of the art)

| Option | UI | Engine | TV | Windows | Verdict |
|---|---|---|---|---|---|
| RN + Expo | RN | JS bridge | tvos fork (lags releases) | Electron only; no RN-Windows WebRTC | ❌ base64 data-path tax |
| Flutter + Dart | Flutter | Dart | community-grade | Flutter desktop | prototype only |
| KMP + Compose (Kotlin engine) | Compose | JVM/ART | ✅ `androidx.tv:tv-material` | Compose Desktop ~120 MB | excellent, but user picked Tauri |
| **Rust engine + Compose UI + Tauri/React UI** | Compose + React | **Rust (once)** | ✅ first-party TV | ✅ ~5–10 MB | ✅ **chosen — but status (2026-12-11): TV is plain Compose/Material3, NO `androidx.tv`; Windows GUI shipped 2026-12-11 (MSVC Build Tools installed; NSIS+MSI bundles built and silent-install tested); ~5–10 MB binary parity claim still unproven (raw exe ~10.3 MB, NSIS setup 2.6 MB). Android-phone + desktop + Rust engine proven.** |
| Rust + 3 native UIs | Compose/SwiftUI/React | Rust | ✅ | ✅ | most work, no benefit |
| Two engines (Kotlin+Rust) | Compose + React | 2× | ✅ | ✅ | +40% work, divergence risk |

## Why Rust engine (speed facts)

At 1 GbE (125 MB/s) Rust/Kotlin/Node all saturate. Rust wins where it
matters for "super fast": 2.5/10 GbE, many-small-file storms, lossy Wi-Fi
(QUIC congestion control), zero-copy (`sendfile`/`TransmitFile`/
`copy_file_range`), BLAKE3 3–7 GB/s, no GC/bridge pauses. And it's
**already required** by the chosen Tauri shell — one engine, not two.

Versions pinned (verified Dec 2026): Tauri 2.13, UniFFI 0.33
(JNI backend experimental, JNA fallback), `quinn`, `rustls`, `blake3`,
`mdns-sd`, `axum`, `cargo-ndk`, Compose Multiplatform 1.13 (Dec 1 2026;
Android/iOS/Desktop Stable, Web Beta), `react-native-tvos` 0.86-stable
(only relevant to the rejected RN path).

> **Correction (2026-12-11) — researched ≠ in use:** Core deps are
> `anyhow`/`blake3`/`serde`/`tokio` + `mdns-sd` 0.22; UniFFI 0.33.0 via
> the JNA Android path (not experimental JNI); `qrcode` CLI-only; **no**
> `quinn`/`rustls` in core; `axum` only in the placeholder signaling
> crate. Android uses Compose BOM 2024.10.01, not CMP 1.13. Tauri 2.13 /
> CMP 1.13 above were the Dec-2026 current versions at research time.
>
> **Status (2026-12-13): superseded in part.** LAN TLS (`rustls`)
> landed 2026-12-12 (P3 Phase 0) and the signaling server v1
> (register/presence/rooms) is implemented (Phase 2) — the "no
> `rustls` in core / placeholder signaling" clauses above describe
> 2026-12-11, not today. Phase 3 direct (iroh) gates 1–3 PASS
> (M1+M2 mobile direct PASS; Gate 5 PC substitute legs PASS, formal
> firewall leg manual/open; Wi-Fi longevity PASS — 4 GiB, 361 s,
> 11.9 MB/s, hash-identical). Mobile testing is CLOSED by user
> decision 2026-12-13 (Gate 4 ≥8/10 and 2 GB-over-mobile waived;
> Wi-Fi only; free-only, no Tailscale; iroh primary + signaling
> tunnel fallback, WebRTC preserved/P4-forced). P2 GUI is done
> (polish left: code signing, Explorer integration, firewall/UAC
> guidance); P4 browser+swarm and P5 iOS are not started; P0 real-LAN
> and P1 real-TV gates remain open/hardware-blocked.

## Costs accepted

- Three languages (Rust, Kotlin, TS) — buys native TV + tiny Windows app.
- Two UIs (~8 screens each) — kept dumb: render `TransferSnapshot`,
  send intents.
- Rust learning curve — mitigated by P0 CLI-only spike (no UI) first.
- UniFFI+NDK plumbing (~2–3 days) — `cargo-ndk`; Gobley/OxiKT exist if
  Gradle integration fights back. **Retired (2026-12-11):** `cargo-ndk`
  arm64 build verified; Gobley/OxiKT fallback never needed.
- **Validated where it matters (2026-12-11):** coarse-grained blocking
  FFI + pollable handles work in-process on Android (send/serve/hash,
  progress/cancel via `TransferHandle` polling).

## Free-services constraint honoured

$0/month: Cloudflare TURN (1,000 GB/mo free) + STUN, Worker/DO signaling,
Pages hosting, local builds, GitHub Releases. See `04-network-paths.md`.

**Status (2026-12-13):** Free-only is now a user-locked constraint
(no paid services/cards, no Tailscale). Cloudflare TURN above is the
original research, not the shipped WAN path: iroh is primary with a
signaling-tunnel fallback, and WebRTC is preserved/P4-forced. A
paid-TURN fallback would need a billing card, which is why the
free-only decision strengthens iroh-primary (see `14-p3-wan-design.md`).
