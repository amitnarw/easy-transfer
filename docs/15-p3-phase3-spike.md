# 15 — P3 Phase 3 direct-transport spike synthesis (2026-12-12)

Status: **spike synthesized; decision = spike-first `iroh`, gated.** Three
parallel research agents (QUIC/iroh, WebRTC/TURN, codebase integration
survey) reported 2026-12-12, plus main-agent Phase 0 checks. Each agent
scored only its assigned option, so the cross-option decision below is the
main agent's synthesis, not any single report's. Docs/14 D8 is the design
authority; this doc records the spike outcome and the measurement gates
that will confirm or overturn the pick.

## Decision

1. **Spike `iroh` 1.7.0 first** (`default-features=false, features=["tls-ring"]`,
   `presets::N0` for trials, pin exact version + lockfile), behind the
   existing stream seam (survey §1: `BoxedStream`/`ConnMeta` in
   `transfer.rs:108-128`; third producer, `serve_stream` untouched).
   For the spike, run the existing inner mTLS inside the iroh stream
   (identical cert fingerprints, zero trust-store change); product shape
   is pubkey→fingerprint mapping in `TrustedRecord` (iroh's authenticated
   `remote_id()` *is* our Ed25519 pubkey — same seed, `SecretKey::from_bytes`).
2. **Raw `quinn` 0.11.12 = loopback/LAN ceiling benchmark only.** No NAT
   traversal, no discovery, no relay — for CGNAT-phone ↔ NAT-PC it means
   hand-building MagicSock-class machinery (rejected in docs/14 D6).
3. **WebRTC (webrtc-rs 0.21.3 PC + libwebrtc Android + Cloudflare TURN)
   is the preserved fallback**, and remains forced anyway for the P4
   browser receiver. It becomes primary if the iroh gates below fail.
4. Signaling tunnel stays the final dial-ladder rung throughout
   (deterministic TCP/WSS path, already gate-proven locally).

## Why not WebRTC now (steelmanning the WebRTC report)

The WebRTC agent's Option A is technically sound and its measurement plan
is preserved below as the fallback. It is not first because, for *this*
pair and *this* week:

- **NAT without a VPS:** ICE/STUN-only usually fails CGNAT↔home-NAT, so
  TURN is mandatory — Cloudflare TURN needs an account (reportedly a
  billing card even for the free 1,000 GB/mo tier), API-secret handling,
  and new minting code in signaling. Iroh's public relays work today with
  no account, and hole-punching may go direct (see IPv6 finding below).
- **Split stack:** webrtc-rs (pre-1.0, Sans-I/O line ~3 months old, 2026
  SCTP stall bug history) on PC + community libwebrtc AAR on Android
  (+6–13 MB APK) + a Kotlin↔Rust UniFFI byte pipe. Iroh is one Rust
  codebase for CLI/GUI/Android, matching the engine's shape.
- **Bulk mechanics:** data channels are message-oriented (16–64 KiB
  chunks, backpressure watermarks, SCTP receive-window/RTT ceilings,
  separate ctrl channel to avoid head-of-line blocking) vs QUIC streams
  carrying our existing framing byte-for-byte via a ~40-line duplex adapter.
- **Security:** WebRTC needs new SDP-fingerprint signing bound to the
  device key; iroh authenticates by pubkey in-handshake, and inner mTLS
  already covers the spike.

WebRTC's genuine edges — libwebrtc's decade of Android handover
hardening, identical stack to browsers (P4) — are why it stays the
documented fallback and the certain P4 addition, behind the same trait.

## Why not quinn now

Cleanest identity story (existing pinning verifiers verbatim), lowest
Android build risk, smallest .so delta — but zero traversal. Benchmark
only; revisit only if iroh's Android build blocks >2 days *and* a STUN
spike punches this pair (neither expected).

## Phase 0 findings (main agent, 2026-12-12)

- **PC has a global IPv6 address** on Wi-Fi (`2405:201:5003:…/64` + /128).
  If the phone's mobile-data connection also has global IPv6, direct v6
  bypasses CGNAT entirely for iroh (and ICE) — the T6 probe (phone
  mobile IPv6?) is therefore decision-critical and runs first when the
  phone is reachable again.
- PC public-IPv4 echo returned empty (inconclusive: double-NAT/CGNAT in
  front of home v4, or echo unreachable). Router WAN IP / UPnP status
  still TBD (router admin page; user-side 2-minute check).
- Toolchain `rustc/cargo 1.100.1` ≥ iroh MSRV 1.91.
- `aws-lc-sys` confirmed **absent** from today's tree (`cargo tree -i`
  no match). Ring-only posture must be re-audited after adding iroh:
  feature unification silently prefers aws-lc-rs if both are enabled.
- Disk prepared for prototype builds: repo `target/debug` (12.2 GB)
  deleted 2026-12-12; release + Android targets kept; ~15 GB free.

## Adoption gates (iroh becomes primary iff all pass)

1. **Android build:** iroh `tls-ring` compiles for `aarch64-linux-android`
   via cargo-ndk; `cargo tree -i aws-lc-sys` empty for host *and* Android;
   `.so` delta < 10 MB; no `ndk-context` runtime panic on device.
2. **PC↔PC:** loopback + LAN two-process transfer works through the
   duplex adapter with hash parity; path events (`Opened/Selected/Closed`,
   `conn.paths()`) log sanely; ceiling measured vs quinn benchmark.
3. **Phone LAN:** PC↔phone same-Wi-Fi runs work (incl. FGS lifecycle,
   screen-off), phone CPU logged (`adb shell top`, /proc stat utime).
4. **Phone mobile (the decision data):** ≥10 trials, 200 MB, alternating
   direction, Wi-Fi off, ≥2 sessions: **direct ≥8/10** → adopt; relay-only
   → measure relay ceiling (public relays ~0.6–2 MB/s class), cap total
   spike relay volume ≲5 GB, and pivot primary to WebRTC+TURN trial.
   Log per trial: path timeline + bytes-by-path, steady MB/s (excl.
   handshake + hash pre-pass), phone CPU/battery/thermal, NAT report,
   home relay + latency. One ≥5 min transfer watches for CGNAT
   mapping-lifetime path drops (direct→relay oscillation is tolerated
   by resume, but logged honestly).
5. **UDP-blocked leg:** PC firewall denies outbound UDP → iroh must
   complete via relay path (`path=relay` in log — functionally satisfies
   the gate wording, not counted as direct success).

Lifecycle rule regardless of outcome: bind the iroh endpoint on demand
(pairing/send/receive), `close()` after ~60–120 s idle — never 24/7 on
mobile data (home-relay WebSocket + heartbeats).

## Integration map (from survey; file:line in that report)

- Stream seam: `IoStream`/`BoxedStream`/`ConnMeta{via}` +
  `serve_stream` (`transfer.rs:108-128,216`), `send_over_stream` (`:598`).
  New: `direct.rs` duplex adapter + `serve_wan_direct_once` /
  `send_files_wan_direct` cloned from `:906-1014` flow (register → room →
  `run_pake` unchanged → direct connect → `via:"wan-p2p"`), tunnel
  fallthrough on failure. No unified `PeerTarget` exists; parallel entry
  points are the smallest move.
- Signaling: client adds `"wan-p2p"` cap (`signaling.rs:79`); candidate/
  address hints can ride opaque relay payloads (new `0x05` first byte,
  `tunnel.rs:32-40`) with zero server changes. Iroh product shape:
  `presets::Minimal` + `EndpointAddr` hints via signaling rooms (no
  public-DNS publication); spike shape: `presets::N0`.
- Identity/trust: `Identity` seed→iroh `SecretKey` in-crate
  (`crypto.rs:354-363` pattern); spike = inner mTLS overlay; product =
  `pubkey`/`device_id` on `TrustedRecord` (`crypto.rs:535-540`).
- Observability gap to close for the gate: path-type in `SendStats`
  (`transfer.rs:498-508`) + FFI mirror; today only `via` + debug prints.
- Shells later: FFI `start_send_wan_p2p` / `start_serve_wan_p2p_once_gated`
  cloned from `transfer-ffi/lib.rs:528-563,673-730` (+ bindings regen);
  CLI `--direct` following `--sweep` pattern (`transfer-cli/main.rs:310-324`).
- Deferred known-device picker (unchanged, still Phase 3+): server
  `pair-request/session-invite/accept/reject` routed via
  `presence[device_id].online_tx` (`server/signaling/main.rs:51-69`),
  client `lookup` (`:431-484` exists server-side, zero callers), long-lived
  registered client, FFI `PresenceHandle`/`InviteHandler`.

## WebRTC fallback plan (preserved from agent report)

webrtc-rs `=0.21.3` pinned PC-side; Android `io.github.webrtc-sdk`
`android-prefixed-stripped` first (arm64 APK delta +6–13 MB est.);
Cloudflare TURN trial (free 1,000 GB/mo, then \$0.05/GB; short-TTL creds
minted server-side after pairing; verify billing-card requirement and
egress-GB model in trial); inner mTLS inside data channel primary +
Ed25519-signed DTLS-fingerprint binding defence-in-depth. Trial list
T1–T14 (LAN interop, browser T3, STUN-only mobile T5a–c, IPv6 T6,
relay-only T7–T9, screen-off/handover T10, MTU/loss T11, chunk A/B T12,
SDP-MITM negative T14) stands as the fallback's measurement plan.

## Risks carried forward

- Iroh churn: pin lockfile; public relays support latest stable only
  (budget periodic bumps). Paid ladder if needed: Pro \$19/mo 5 MB/s;
  Phase 4 self-hosted `iroh-relay` on VPS (preferred).
- QUIC flow-control windows on high-RTT mobile paths can cap throughput —
  tune + measure with/without.
- CGNAT absolute UDP timeouts (~50–75 s in one 2026 report) may oscillate
  long transfers direct↔relay; resume tolerates, logs must show it.
- `rustls 0.23.48` deprecates `ring` (PQ kex); iroh 1.7 `tls-ring-ml-kem`
  is the pure-Rust upgrade path later — separate deliberate step, not spike.
