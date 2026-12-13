# EasyTransfer — Overview

## One-page summary

**Build a cross-platform file transfer app that sends any file of any size between any devices, on the same Wi-Fi or not, resumably.**

Scenarios in scope:

- Android phone ↔ Windows laptop (and vice versa)
- Laptop ↔ laptop
- Android TV ↔ Android phone (and vice versa)
- iPhone ↔ Android (and vice versa) — phase 2
- Any device → any other device

## What already exists

This problem is largely solved for same-Wi-Fi transfers by **LocalSend**
(103k★, Apache-2.0, Win/Mac/Linux/Android/iOS/FireOS). Building a clone
would be reinventing the wheel.

## The gap we fill

From repo/Reddit/issue research (see `01-landscape.md`, `02-user-pain-points.md`):

1. **No resume anywhere in the direct-transfer tools.** A failed transfer
   restarts from byte zero. LocalSend has 10+ open resume requests.
2. **Android TV is broken in every incumbent.** No usable D-pad flow,
   remote cannot accept transfers in LocalSend; Google has not shipped
   Quick Share for TV.
3. **No real WAN fallback in LAN tools.** LocalSend's WebRTC path is
   merged but disabled (`webRTCEnabled = false`, PR #2204). PairDrop/croc
   do WAN but are slow/CLI/browser-only for large files.

## Product thesis

> **"Send any file, any size, to any device — same Wi-Fi or not.
> If it drops, it resumes. If it's a TV, it works with the remote."**

## Architecture in one line

One **Rust engine** (discovery, protocol, chunking, resume, hashing,
crypto, transports) linked in-process into:

- **Kotlin + Jetpack Compose (+ `androidx.tv:tv-material`)** — Android, Android TV, later iOS via Compose Multiplatform
- **Tauri 2 + React + TypeScript** — Windows, macOS, Linux desktop shells
- **Headless CLI** — reference implementation and P0 test vehicle

Plus a tiny signaling server (pairing/NAT negotiation only — never touches file bytes) and free cloud services (Cloudflare TURN/STUN) for WAN.

## Non-goals

- Cloud drive / sync engine (Syncthing owns that)
- AirDrop wire compatibility (AWDL reverse engineering — brittle)
- BitTorrent transport (see `10-torrent-analysis.md`)
- Six platform UIs at once

## Free-services constraint

Budget must work on $0/month free tiers (verified 2026-12):
Cloudflare Realtime TURN 1,000 GB egress/month free, STUN unlimited,
Workers/Durable Objects free tier, localhost builds, GitHub Releases.
See `04-network-paths.md` and root `README.md`.

## Status

Updated 2026-12-13 — see `README.md` Status section and
`12-roadmap.md` for the living checklist (this file is the stable thesis;
README tracks execution).

- **P0 loopback-verified; real-LAN gate still open (hardware-blocked):**
  Rust engine + CLI transfer/resume verified on loopback at 10 GB scale
  (kill → resume → BLAKE3 match). The real-LAN gate (second computer,
  ≥85% of `iperf3`, 20 GB) is still open pending a second computer;
  phone↔PC transfers over real Wi-Fi have been verified at smaller
  sizes instead.
- **P1 phone largely implemented; real-TV gate still open:** UniFFI
  engine hosting in a foreground service, multicast+mDNS+sweep
  discovery, QR pairing (CLI/TV display, phone scan), SAF receive
  folder, share-sheet send, receive-confirmation prompt with trusted
  devices, progress + cancel, and a TV-landscape activity (phone-as-TV
  verified; real-TV/emulator 5 GB gate still open — needs a TV image
  + x86_64 `.so`).
- **P2 done (2026-12-11); polish landed 2026-12-13:** MSVC Build Tools
  installed; Tauri desktop GUI (manual + discovered-peer send,
  prompted receive with trust, hash, tray/close-to-tray, NSIS/MSI
  installers) verified phone↔GUI both directions incl. silent
  install/uninstall. Explorer integration (registry verb + argv
  prefill) and firewall/UAC guidance text landed 2026-12-13; code
  signing decided against (no paid cert under free-only — unsigned
  installs with expected SmartScreen prompts).
- **P3 WAN: Phases 0–2 done; Phase 3 direct (iroh) gates 1–3 PASS.**
  M1+M2 mobile direct PASS; Gate 5 PC substitute legs PASS (formal
  firewall leg manual/open); 512 MB mobile longevity incomplete (stall
  guard + bitmap worked; do-not-resume on mobile); Wi-Fi longevity
  PASS (4 GiB, 361 s, 11.9 MB/s, hash-identical).
- **User decision (2026-12-13) — mobile testing CLOSED:** 5G/4G
  accepted as tested properly; Gate 4 ≥8/10 and the 2 GB-over-mobile
  gate are waived. All future transfer testing is Wi-Fi only.
  Free-only (no paid services/cards, no Tailscale); iroh primary +
  signaling tunnel fallback, WebRTC preserved/P4-forced. This
  supersedes the Cloudflare TURN/STUN WAN wording above as the
  current path.
- **Not started:** P4 (browser + swarm) and P5 (iOS). Open hardware
  gates remain as above (P0 real-LAN; P1 real-TV; 10 GB phone→CLI
  run). See `12-roadmap.md`.
