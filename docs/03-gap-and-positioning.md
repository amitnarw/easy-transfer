# 03 — The gap and positioning

> **Implementation status (2026-12-11):** Positioning below is the original
> plan. LocalSend v2 interop has **not** shipped (own-mode only so far),
> TV-first is a skeleton (plain-Compose `TvActivity`, no `androidx.tv`),
> and swarm mode has not started. Details inline.
>
> **Status (2026-12-13):** The positioning is unchanged. P3 has since
> shipped Phases 0–2 and Phase 3 direct (iroh) gates 1–3 PASS (M1+M2
> mobile direct PASS; Gate 5 PC substitute legs PASS, formal firewall
> leg manual/open; Wi-Fi longevity PASS — 4 GiB, 361 s, 11.9 MB/s,
> hash-identical). Mobile testing is CLOSED by user decision
> (2026-12-13: Gate 4 ≥8/10 and 2 GB-over-mobile waived; Wi-Fi only
> henceforth; free-only, iroh primary + signaling tunnel fallback,
> WebRTC preserved/P4-forced). P4 browser+swarm and P5 iOS are still
> not started; the real-TV/emulator 5 GB gate (P1) and the P0 real-LAN
> gate remain hardware-blocked/open.

## Thesis

> **"Send any file, any size, to any device — same Wi-Fi or not.
> If it drops, it resumes. If it's a TV, it works with the remote."**

## Three pillars (priority order)

1. **Resume anything.**
   Per-chunk bitmap, crash-safe, survives app kill / reboot / Wi-Fi drop.
   This is what makes "any size" real. Nobody in the direct-transfer
   category ships it today (Syncthing/croc do, but wrong UX).

2. **TV-first.**
   10-foot UI, D-pad, QR-code pairing ("TV shows QR → phone scans → file
   flies"). Google has not shipped Quick Share for TV; LocalSend TV is
   broken; SFTTV is closed/ad-riddled/flaky. This is the clearest open lane.
   *Status (2026-12-11): skeleton only — plain-Compose `TvActivity` (no
   `androidx.tv`); phone-as-TV verified, real-TV/emulator 5 GB gate pending.
   QR works, but scanned fingerprints are NOT auto-trusted.*

3. **Any network.**
   LAN → hotspot → QR/manual IP → P2P hole punch → relay. Automatic ladder,
   E2E encrypted end-to-end.

## Distribution hack: LocalSend v2 interop

Implement LocalSend Protocol v2.2
(`/api/localsend/v2/register|prepare-upload|upload|prepare-download|download|info|cancel`).
Users can send to anyone who already has LocalSend on day one.
Our transfers resume; theirs don't (all-or-nothing). Instant credibility,
instant demo, no cold-start problem.
*Status (2026-12-11): NOT shipped — no day-one LocalSend interop. Shipped
product is EasyTransfer-to-EasyTransfer only (own protocol/discovery;
multicast group borrowed, JSON announce is EasyTransfer's own).*

## Durable moat (honest assessment)

LocalSend will likely ship resume + WebRTC eventually (PR #2204 merged,
signaling server exists). Our window is:

- **TV experience** (hard to retrofit into their phone-first UI)
- **Big-file reliability** (resume + swarm mode)

Move fast on those two; accept this could also be a learning project if
upstream lands first.

## Swarm mode (differentiator, phase 3)

Send one 20 GB movie to three TVs: upload once, seed to all three
(torrent-style piece exchange between receivers). Nobody in this category
does 1→N. Reuses the chunk/bitmap layer. See `10-torrent-analysis.md`.
*Status (2026-12-11): still future — P4, alongside the browser receiver.
The 1→1 chunk/bitmap reuse is proven; 1→N has not started.*

## Naming

Binary/CLI name: `easy-transfer` (short alias `et` TBD in P3+).
