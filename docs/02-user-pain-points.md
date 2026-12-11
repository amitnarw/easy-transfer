# 02 — User pain points (Reddit + GitHub issues, verbatim themes)

> **Implementation status (2026-12-11):** The design-response table below
> is the original plan, not a delivery record. Shipped so far: QR/manual
> entry and UDP subnet sweep for discovery. Not shipped: a diagnostics
> screen ("why can't I see devices?" — log lines / peer list only),
> zero-copy or parallel streams (single stream, per-chunk bitmap persist),
> a Leanback UI (plain Compose — see `07-platform-constraints.md`), and
> the iOS/browser rows (placeholders only).

## The complaints, ranked

1. **"Only works on the same network."** The #1 LocalSend complaint in
   every thread (r/androidapps, r/software, r/selfhosted, r/foss).
   Workarounds users resort to: Tailscale, phone hotspots, cloud drives,
   messengers. GitHub: #2469 (WAN/STUN/TURN, 9+ reactions), #3454, #3160,
   Discussion #3655 ("send 1.1 GB to my father in another city → had to
   fall back to cloud").

2. **No resume; interrupted = restart from zero.**
   LocalSend open issues: #1191, #2820, #2824, #2934, #3682, #3762,
   #3741 (share-via-link 403/SSL on pause), #2440. Reddit: "after one
   batch it can't handle a second; restart both devices."

3. **Discovery fails outside home Wi-Fi** — guest Wi-Fi, AP/client
   isolation, VPNs, Tailscale conflicts, Windows firewall (discovery OK,
   transfer fails), hostel Wi-Fi with one-connection-per-account.
   LocalSend 1.19 added inbound/outbound reachability badges to diagnose.

4. **Inconsistent/slow throughput.** Reddit (r/foss): "500 MB of PDFs,
   timer went 5–10 min → 35 min." Quick Share anecdotes of 2 MB/s.
   Causes: Android Wi-Fi power-save, bad routes, small buffers.

5. **Android TV is unusable.** LocalSend issues: #249 (remote OK key
   cannot confirm), #1264 (cannot control with remote), #2190 (no file
   picker), #2409/#1220/#2476 (crashes on save-folder), #2190, #3627,
   #3335, #3837. Reddit r/foss 2026-08: Android TV ↔ iPad transfers fail
   (`tcp connect error: Host is down`) on TP-Link Deco mesh.

6. **iOS limits.** Videos >~2 GB fail when saving to Photos (must use
   Files). iOS receive requires foreground app + Local Network permission;
   denial fails silently.

7. **Browser tools are slow for video.** PairDrop real test: 24 MB video
   52.42 s (WebRTC) vs LocalSend 4.89 s. Medium files OK, big ones painful.

8. **Quick Share ↔ AirDrop bridge is fragile.** Requires "Everyone for
   10 minutes" on Apple side; device list changes every 10 min; observed
   "waiting…" with no notification appearing under firewall/VPN.

## Design responses (mapped)

| Pain | Our response |
|---|---|
| Same-network only | Discovery ladder + WAN ladder (`04-network-paths.md`); P2P + TURN fallback — *status 2026-12-11: LAN discovery shipped; WAN/P2P/TURN not yet* |
| No resume | Chunk bitmap persisted on disk; resume <2 s re-transfer (`06-transfer-protocol.md`) — *status: "<2 s" is an unmeasured target; sender re-hashes the whole file before connecting, so resume pays a full hash pre-pass* |
| Discovery failures | QR/IP entry, subnet sweep, diagnostics screen ("why can't I see devices?") — *status: QR/manual + sweep shipped; diagnostics screen does not exist (log lines / peer list only)* |
| Slow transfers | Zero-copy, 1–4 MB buffers, parallel streams, wake locks (`11-performance.md`) — *status: zero-copy/parallel streams not implemented; single stream, per-chunk bitmap persist* |
| TV unusable | Leanback UI, D-pad focus, big QR, trusted-device auto-accept — *status: plain Compose, not Leanback/`androidx.tv` (see 07)* |
| iOS limits | Honest foreground-receive UI, Files-app save path — *status: placeholder only* |
| Browser limits | Chromium File System Access streaming; explicit ~2 GB cap elsewhere — *status: placeholder only* |

> **Performance anchor (2026-12-11):** ~40 MB/s same-disk loopback including
> the hash pre-pass, and ~20 MB/s PC↔phone over Wi-Fi observed — well under
> the "40–110 MB/s" expectation in `04-network-paths.md` / `11-performance.md`.

## Sources

See `sources.md` for links (Reddit threads, issue numbers, articles).
