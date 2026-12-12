# 05 — Architecture

## Three layers

```
┌──────────────────── UI (what users see) ────────────────────┐
│  Kotlin + Jetpack Compose        React + TypeScript          │
│  → Android, Android TV           → Windows, macOS, Linux     │
│  → later: iOS via Compose MP     (Tauri 2 shells)            │
└───────────────┬──────────────────────────┬──────────────────┘
                │ UniFFI (Kotlin↔Rust)     │ Tauri commands/events
┌───────────────▼──────────────────────────▼──────────────────┐
│              Rust engine  (ONE crate, all platforms)         │
│  discovery · protocol · chunking · resume · hashing · crypto │
│  LAN transport · WAN/WebRTC client · relay client            │
└──────────────────────────────────────────────────────────────┘
```

- **Rust = engine.** A library, not a server process. Linked into the
  Tauri binary on desktop; loaded as `.so` on Android; static lib on iOS.
  No localhost HTTP, no sidecar.
- **Kotlin = UI only** (Android/TV now, iOS later via Compose MP).
- **React = UI only** (desktop). Tauri's backend *is* the Rust engine.
- **Signaling server** (Rust/axum or Cloudflare Worker+DO): pairing +
  ICE negotiation only. Never touches file bytes.

## Why this split (decision trail in `08-stack-decision.md`)

- RN/Expo rejected: JS-bridge base64 tax on the data path, no RN-Windows
  WebRTC, TV fork lag. LocalSend proves Flutter works but TV support is
  community-grade and Windows zero-copy is weaker than Rust.
- KMP-everywhere rejected by user choice of Tauri for Windows (Tauri is
  Rust; cannot call Kotlin). Two engines (Kotlin+Rust) = +40% work and
  divergence risk. One Rust engine + two UIs is the resolution.
- Compose Desktop rejected in favour of Tauri (~10 MB installer vs
  ~120 MB JVM, instant startup). Throughput at 1 GbE is identical;
  Rust wins at 2.5/10 GbE, small-file storms, lossy Wi-Fi.

## Engine modules (`core/transfer-core`)

| Module | Responsibility | Status (2026-12-11) |
|---|---|---|
| `discovery` | mDNS (`_easytransfer._tcp`), UDP multicast, subnet sweep, QR payload, manual IP | ✅ multicast announce+listen, mDNS register/browse (mdns-sd), UDP-probe sweep, QR payload/gen/parse |
| `protocol` | Manifest, chunk bitmap, resume FSM, framing (incl. LocalSend v2 compat layer) | ✅ own-mode framing + bitmap resume; ❌ LocalSend v2 compat layer |
| `transport` | LAN TCP+TLS (`rustls`), QUIC (`quinn`), WebRTC data channel client, TURN client | 🟡 LAN TCP+TLS + WAN AEAD tunnel via signaling (2026-12-12); ❌ QUIC/WebRTC/TURN direct P2P (Phase 3 spike gate) |
| `transfer` | Streaming sender/receiver, parallel chunk streams, flow control, cancel | 🟡 single-stream sender/receiver + progress/cancel tokens; ❌ parallel streams, flow control |
| `crypto` | BLAKE3/SHA-256 verification, X25519 device keys, PAKE session keys (WAN) | 🟡 BLAKE3 + Ed25519 device identity/cert pinning (2026-12-12); ❌ PAKE/X25519 (WAN phases) |
| `store` | On-disk bitmap persistence, partial-file management, history DB | 🟡 bitmap sidecar + partials (persist per chunk); ❌ history DB |

Shells: Android (UniFFI + foreground service) ✅ implemented; desktop
Tauri 🟡 first slice implemented 2026-12-11 (send/manual-peer,
prompted receive+trust, hash, discovery picker, tray, installers);
signaling server v1 implemented (WS register/presence/rooms; engine+CLI+Android+GUI WAN clients via room/typed pairing, Phase 2); browser receiver is a
static placeholder.

## FFI rule (makes or breaks performance)

Do **not** call across Kotlin↔Rust per chunk. Coarse-grained only:

- Rust exposes: `start_send()`, `accept()`, `pause()`, `cancel()`,
  `TransferSnapshot` (progress, speed, ETA, state).
- UI polls/subscribes to snapshots (~10/sec), not bytes.
- Callbacks for state transitions only.
- JNA/JNI overhead → ~0.001% instead of ~30%.

Android: UniFFI 0.33 (`cdylib` per ABI via `cargo-ndk`); new experimental
JNI backend if stable, else JNA with coarse calls.
Desktop: Tauri commands/events directly into `transfer-core`.

## Signaling (WAN pairing only)

6-character room code or QR → Worker/DO (or axum) exchanges SDP/ICE →
WebRTC/QUIC data path → TURN fallback. Session key derived via SPAKE2
from the code/QR secret (see `06-transfer-protocol.md`) so the relay
cannot MITM or brute-force a short code.

## Browser receiver

Vanilla JS + WebRTC page (Cloudflare Pages). Chromium: File System Access
API streams to disk (any size). Safari/Firefox: honest ~2 GB cap.
Never buffer whole files in memory.

## Repo layout

```
D:\amit\easy-transfer\
├─ core/                        # Rust workspace
│  ├─ transfer-core/            # engine
│  ├─ transfer-ffi/             # UniFFI surface → Kotlin
│  └─ transfer-cli/             # headless send/serve (P0 vehicle + conformance ref)
├─ apps/
│  ├─ android/                  # Kotlin + Compose + androidx.tv
│  └─ desktop/                  # Tauri 2 + React + TS
├─ server/signaling/            # axum (or Cloudflare Worker)
├─ web/receiver/                # WebRTC browser receiver
└─ docs/
```
