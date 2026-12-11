# 01 — Landscape (checked repos, December 2026)

Stars/licenses/pushed dates verified via GitHub API on 2026-12-11.

> **Implementation status (2026-12-11):** EasyTransfer is own-mode only so
> far — no LocalSend wire compatibility is shipped (see Interop strategy
> below). Its own discovery borrows LocalSend's multicast group
> `224.0.0.167:53317` but uses EasyTransfer's own JSON announce:
> discovery-shaped, transfer-incompatible. Competitor facts in this file
> are a 2026-12-11 snapshot — re-verify before citing them as current.

| Project | ★ | Platforms | Transport | WAN? | Resume? | TV? | License | Verdict |
|---|---:|---|---|---|---|---|---|---|
| **LocalSend** | 103,276 | Win/Mac/Linux/Android/iOS/FireOS | HTTPS/TCP, UDP multicast discovery | ❌ (WebRTC merged, disabled) | ❌ | ❌ broken | Apache-2.0 | The default. Benchmark + interop target. |
| **Quick Share** | closed | Android/Win; limited iOS/Mac via AirDrop bridge (Pixel 8a+, some Galaxy) | BLE/BT discover → Wi-Fi direct | QR link uploads to Google (10 GB/24h, 24h expiry) | ❌ | partial | proprietary | Best all-Android. Not universal. |
| **AirDrop** | closed | Apple only | AWDL + BLE | ❌ | ❌ | ❌ | proprietary | Fastest in-ecosystem, locked. |
| **PairDrop** | 12,012 | any browser | WebRTC + Node signaling + TURN | ✅ (rooms/pairing) | ❌ | browser only | GPL-3.0 | Zero-install; needs internet; slow on big files (24 MB ≈ 52 s in one real test vs LocalSend 4.89 s). |
| **Syncthing** | 91,631 | all | BEP TCP/QUIC + relay | ✅ | ✅ block-level | ❌ | MPL-2.0 | Sync, not send. Brilliant engine, wrong UX for one-off sends. |
| **croc** | 41,148 | CLI + browser | TCP/UDP relay, PAKE, IPv6-first | ✅ | ✅ | ❌ | MIT | Best WAN protocol design to steal from. CLI only. |
| **magic-wormhole** | ~20k | CLI/Python | mailbox + transit relay, PAKE | ✅ | ❌ | ❌ | MIT | Elegant, slow, dev-only. |
| **FlyingCarpet** | 5,407 | Win/Mac/Linux/Android/iOS | ad-hoc hotspot or LAN, Rust+Tauri | ❌ (proximity) | ❌ | ❌ | GPL-3.0 | Best "no infrastructure" answer. |
| **KDE Connect** | 4,249 | Win/Mac/Linux/Android/iOS | LAN TCP + TLS | ❌ | ❌ | ❌ | GPL-3.0 | Feature-rich, not transfer-first. |
| **Taildrop** | closed | all (Tailscale) | WireGuard mesh | ✅ | ❌ (alpha) | ❌ | proprietary | Works, but account + own devices only. |
| **BIShare** | 14 (new) | Win/Mac/Linux/Android/iOS + web | Flutter + Rust, mDNS + links | ✅ 100 GB links | ❌ | ❌ | Apache-2.0 | LocalSend + browser/links. Validates Flutter+Rust stack, not a moat. |
| **Warpinator** | 1,608 | Linux-focused | LAN TCP | ❌ | ❌ | ❌ | GPL-3.0 | Linux Mint's. Dated. |
| **OpenDrop / OWL** | 1,576 (OWL) | macOS/Linux | real AWDL reimplementation | ❌ | ❌ | ❌ | GPL-3.0 | Reverse-engineered AirDrop. Research toy; Apple breaks it. |
| **Send Anywhere / AirDroid / Xender / SHAREit / Feem** | closed | all | cloud relay / Wi-Fi Direct | ✅ | varies | ❌ | proprietary | Ads, accounts, telemetry, size caps. SHAREit security history — skip. |
| **Send Files to TV (SFTTV)** | closed | Android/TV/FireTV/Win/Mac/Linux | TCP/UDP 45001, LAN only | ❌ | ❌ | ✅ (its purpose) | proprietary | 10M+ downloads. See `09-send-to-tv-analysis.md`. |

## LocalSend deep dive (the incumbent to interoperate with)

- Repo: `localsend/localsend` (Dart/Flutter UI, Rust core in monorepo),
  protocol spec in separate repo `localsend/protocol` (v2.2).
- Discovery: UDP multicast to `224.0.0.167:53317` (pinned to
  `224.0.0.0/24` because some Android devices reject other multicast
  groups), plus HTTP `/api/localsend/v2/register` fallback and subnet scan.
- Transfer: plain HTTP(S) over TCP 53317. **"Local" lives entirely in
  discovery, not transfer** — manual IP + port-forward works today.
- Fingerprint = SHA-256 of the on-the-fly TLS certificate (HTTPS/mTLS).
- v1.19.0 (2026-11-24): checksums opt-in (off by default), HTTPS badge fix,
  reachability diagnostics, CLI. Described by maintainers as
  "a small interim release before WebRTC is stable".
- WebRTC: PR #2204 "feat: webrtc discovery" merged 2026-11-23, Rust
  signaling server exists, but `webRTCEnabled = false` in the shipping app.
  Unfinished v3 drafts conflict with implementation.
- Open feature requests: WAN/STUN/TURN #2469, cellular transfer #3454,
  simultaneous LAN+WAN #3160, WebRTC speed #2670, Wi-Fi Aware draft PR #3806.
- Discussion #3655 collects WAN approaches (document manual IP → pairing +
  signaling + hole punching → optional TURN relay).

**Interop strategy:** implement LocalSend Protocol v2.2 so EasyTransfer can
send to / receive from anyone who already has LocalSend on day one. Our
value-add (resume, TV UX, WAN) layers on top. LocalSend sends are
all-or-nothing; ours resume. See `protocol.md`.

> **Status (2026-12-11):** Not implemented. No LocalSend wire compat has
> shipped; EasyTransfer currently talks only to EasyTransfer. Discovery
> borrows multicast `224.0.0.167:53317` with its own JSON announce, so it
> is discovery-shaped but transfer-incompatible with LocalSend.

## PairDrop deep dive

Fork of Snapdrop. WebRTC data channels, Node signaling, TURN for
behind-NAT. Persistent pairing via 6-digit code/QR, temporary public rooms.
Needs internet even on LAN (signaling). Browser-held files in memory limit
large transfers; no documented resume.

## croc deep dive (design source for WAN)

PAKE-based E2E (code → key), relay fallback, resume, IPv6-first, browser
version interoperable with CLI. Lessons: PAKE for short codes, relay as
fallback not default, resume as first-class.

## Syncthing lesson

Block-level resume, relay, NAT traversal all solved — but it is continuous
sync with a config-heavy UX. We borrow block indexing ideas, not the product.

## Pattern across the field

Every incumbent is at least one of: ecosystem-locked, browser-only and slow
on big files, CLI-only, or a sync tool. Nobody combines **LAN speed + WAN
fallback + resumable + TV-first**. That combination is our thesis.
