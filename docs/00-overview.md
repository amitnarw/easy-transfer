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

P0 in progress: Rust engine + CLI spike (LAN transfer + resume gate).
See `12-roadmap.md`.
