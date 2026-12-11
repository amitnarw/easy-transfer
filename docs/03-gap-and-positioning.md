# 03 — The gap and positioning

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

3. **Any network.**
   LAN → hotspot → QR/manual IP → P2P hole punch → relay. Automatic ladder,
   E2E encrypted end-to-end.

## Distribution hack: LocalSend v2 interop

Implement LocalSend Protocol v2.2
(`/api/localsend/v2/register|prepare-upload|upload|prepare-download|download|info|cancel`).
Users can send to anyone who already has LocalSend on day one.
Our transfers resume; theirs don't (all-or-nothing). Instant credibility,
instant demo, no cold-start problem.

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

## Naming

Project folder: `D:\amit\easy-transfer`. Binary/CLI name: `easy-transfer`
(short alias `et` TBD in P3+).
