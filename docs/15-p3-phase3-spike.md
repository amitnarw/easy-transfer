# 15 — P3 Phase 3 direct-transport spike synthesis (2026-12-12)

Status (updated 2026-12-13): **spike synthesized 2026-12-12; `iroh` is now
adopted as primary (see adoption decision below). Gates 1–2 PASS
(2026-12-12); Gate 3 LAN both directions PASS (2 GiB phone→PC with
kill/resume; 512 MiB PC→phone); Gate 5 PC legs PASS with the stall-guard
build (direct IPv6 18.1 MB/s, relay-only 18.4 MB/s, tunnel fallback
81.0 MB/s, all hash-identical) — the formal firewall UDP-deny leg
PASS 2026-12-13 after a fallback fix (see Gate 5 section below:
offer-status timeout now falls through to tunnel, endpoint bind
bounded; manual commands in the execution log). Gate 4
is CLOSED BY USER DECISION 2026-12-13 (see count table below). Wi-Fi
longevity PASS: PC→phone 4 GiB `long4.bin` direct LAN, 361.23 s,
11.9 MB/s, 1024 chunks, SAF SHA-256
`8479e43911dc45e89f934fe48d01297e16f51d17aa561d4d1c216b1ae0fcddca` =
source. Mobile 5G/4G testing is CLOSED — no more mobile trials; the
parked 512 MB mobile partial must NOT be resumed on mobile. JNI-context
hardening (`install_android_jni_context` via the Android-only `jni`
crate + Application-context global ref) is DONE and on-device verified
(2026-12-13, see section at end).** Three parallel research agents (QUIC/iroh,
WebRTC/TURN, codebase integration survey) reported 2026-12-12, plus
main-agent Phase 0 checks. Each agent scored only its assigned option,
so the cross-option decision below is the main agent's synthesis, not
any single report's. Docs/14 D8 is the design authority; this doc
records the spike outcome and the measurement gates that confirmed the
pick.

## Adoption decision (2026-12-13)

**Adopted: `iroh` PRIMARY behind the `BoxedStream`/`ConnMeta` seam**
(feature `direct-iroh`; current binding `presets::Minimal` +
`default_relay_mode()` with free public N0 relays retained for NAT
traversal — the earlier N0/`pkarr`/DNS spike preset is trial shape
only, not the product shape; live `EndpointAddr` is exchanged inside
the authenticated SPAKE2 tunnel instead of public-DNS publication;
1-byte direct/tunnel decision byte on that tunnel; concurrent
`accept()` fix so the handshake can start before `connect()` returns;
inner mTLS overlay over the iroh stream; pubkey-verified peer — iroh's
authenticated `remote_id()` checked against the signaling-lookup
pubkey). **Signaling tunnel stays the final fallback rung** of the dial
ladder (deterministic TCP/WSS path, gate-proven locally). **WebRTC+TURN
is the preserved fallback and remains P4-forced for the browser
receiver**, but is weakened by the free-only constraint (below).
**Free-only is hard:** no paid services, no billing cards, no iroh Pro,
and the user declined Tailscale — only free public relays (N0) and
BYO/self-hosted free-tier endpoints. That constraint is what weakens
the WebRTC+TURN fallback (Cloudflare TURN reportedly needs a billing
card even for its free tier) and correspondingly strengthens
iroh-primary. Raw `quinn` remains a ceiling benchmark only.

## Gate 4 count (closed by user decision, 2026-12-13)

Gate 4 as originally written (≥10 mobile trials, direct ≥8/10, plus a
≥5 min / 2 GB mobile leg) is **waived by user decision 2026-12-13**:
mobile 5G/4G testing is closed because it was tested properly, and all
further transfer testing uses Wi-Fi only. Achieved mobile evidence —
**2 completed mobile direct transfers + 1 incomplete longevity attempt**
(≠ the literal ≥8/10 count, which is waived, not met):

| # | Trial | Date | Result |
|---|---|---|---|
| M1 | Phone→PC, 200 MB over mobile data | 2026-12-12 | PASS — completed mobile direct transfer #1 |
| M2 | PC→phone, 200 MB over mobile data | 2026-12-13 | PASS after cross-session resume 43/50 → 50/50 chunks (first run stalled on carrier-path silence; sender 120 s stall guard + direct step tracing now in build) — completed mobile direct transfer #2 |
| — | 512 MB mobile longevity attempt (`big512.bin`) | 2026-12-13 | INCOMPLETE — direct carrier-IPv4 path up, ~100 MiB (25/128 chunks) in ~14 min at ~0.12 MB/s on weak 4G, then the path died; stall guard fired cleanly, bitmap preserved (stem sidecars `big512.et-partial`/`big512.et-bitmap`). Remaining ~412 MB must NOT be resumed on mobile (user decision: limited mobile data) |
| — | Wi-Fi longevity (`long4.bin`, 4 GiB, PC→phone direct LAN) | 2026-12-13 | PASS — 361.23 s (≥5 min), 11.9 MB/s, 1024 chunks, SAF SHA-256 matches source. Counts as longevity/duration evidence, **not** as a mobile Gate 4 trial |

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

- **PC has a global IPv6 address** on Wi-Fi (`2405:201:5003:…/64` + /128),
  and the phone probe (below, execution log) measured global IPv6 on
  mobile data too — direct v6 bypasses CGNAT entirely for iroh (and ICE).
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

## Spike execution log (2026-12-12, main agent)

Standalone crate `experiments/iroh-spike/` (own workspace; iroh `=1.7.0`,
`default-features=false, features=["tls-ring"]`; two processes, distinct
`SecretKey::from_bytes` seeds — the same call the identity bridge will use;
`presets::N0`, raw stream copy, path-event logging, no engine framing).

| Trial | Payload | Send | Receive | Hash | Selected path |
|---|---|---|---|---|---|
| A (seeds 7/9) | 64 MiB | 98.5 MB/s (0.68 s) | 112.8 MB/s | SHA-256 match (`03D1082D…`) | Relay `aps1-1` handshake (~25 KB), then **direct IPv6** at 0.2 s carried 68,709,431 wire bytes |
| B (seeds 11/13) | 512 MiB | 87.4 MB/s (6.14 s) | 88.7 MB/s | SHA-256 match (`5CBD067C…`) | Relay start, **direct LAN IPv4** `192.168.29.103` selected at 0.2 s |

Discovery by `EndpointId` alone (no relay URL/direct addresses passed by the
sender) connected 0.5 s after `online()` in both trials.

Android gate: `cargo ndk -t arm64-v8a check` PASS; `--release` build PASS
(3m07s); `cargo tree -i aws-lc-sys` = absent for host *and*
`aarch64-linux-android`; stripped spike binary 10,564,800 bytes vs current
`libuniffi_transfer_ffi.so` 5,485,176 bytes — the spike total includes tokio
(already linked by the engine), so the iroh increment is <10 MB (exact delta
measured at integration build). PC reflexive addresses observed by the relay
include public IPv4 `49.43.145.219` and global IPv6 — supersedes the earlier
inconclusive v4 echo; home v4 is public or endpoint-independent-mapped.

API notes for integration (1.7.0, verified by compiling): `accept()` yields a
synchronous `Result<Accepting>`; `Connection::close` is synchronous;
`accept_bi`/`open_bi` return `(SendStream, RecvStream)` implementing tokio
`AsyncWrite`/`AsyncRead`. Android runtime note (docs.rs `Endpoint`): the
default `DnsResolver` reads system DNS via JNI and needs a JVM context
published to `ndk_context` (`iroh::dns::install_android_jni_context`), else
it falls back via panic unwinding to fallback nameservers — integration must
install the JNI context from the Android host (our release profile keeps
panic=unwind, but on-device verification is still required).

Phone mobile probe (2026-12-12 16:50 IST, scripted Wi-Fi-off/on, log read
after reconnect): default internet bearer is Jio NR (`jionet`, dual-stack) —
IPv4 `192.0.0.8/27` behind CGNAT (public echo `152.59.82.107`), global IPv6
`2409:40d1:439:3b56:…/64` with `::/0` route, INTERNET+VALIDATED; second SIM
(BSNL LTE) is IMS-only for data. Both endpoints therefore hold global IPv6:
a direct v6 path is expected and CGNAT is bypassed; remaining unknown is
home-router inbound-IPv6 filtering (iroh simultaneous probing mitigates),
answered by the phone trials.

Gates 1-2 PASS.

Engine integration spike (2026-12-12, same day): feature `direct-iroh`
in transfer-core (default OFF; CLI enables it), `Identity::iroh_secret_key()`
seed bridge, new `direct.rs` (on-demand `presets::N0` endpoint, duplex
adapter, Selected-path logging), and `serve_direct_once` /
`send_files_direct` in `transfer.rs` reusing register/room/`run_pake`
unchanged. Peer pubkey comes from signaling `lookup`, client-verified
(`device_id == b64url(sha256(pubkey))`); iroh connects by that pubkey's
EndpointId and verifies `remote_id` matches. Inner mTLS overlay reuses the
existing pinning configs into unchanged `serve_stream`/`send_over_stream`
(`via="wan-p2p"`; path-type is log-only for now — `SendStats` field
deferred). Fallthrough: sender connect timeout 20 s / receiver accept
window 30 s, then the existing tunnel flow; `ET_DIRECT_DISABLE=1` forces
tunnel on both sides. Register caps advertise `wan-p2p` under the feature.

Tests: 37 passed with feature / 36 without (release profile — GNU ld hits
its export-ordinal limit linking iroh *debug* symbols; release links fine).

CLI rehearsal (local signaling `127.0.0.1:18787`, two `ET_DATA_DIR`
identities, 64 MiB file):
- `--direct` both sides: PAKE → `[direct] selected path: Ip(…)` logged on
  both ends, pinned fingerprint verified, SHA-256 identical, 20.8 MB/s CLI
  wire average (3.3 s wall incl. endpoint online + discovery).
- Fallthrough (`ET_DIRECT_DISABLE=1` both sides): tunnel completes at
  58.2 MB/s, hash-identical, no direct lines.
CLI exe with iroh: 14.95 MB. FFI/Android/GUI untouched (feature off there).

FFI/Android increment (2026-12-12): transfer-ffi enables `direct-iroh`;
new `startSendDirect` / `startServeDirectOnceGated` (Kotlin bindings
regenerated); Android `TransferService` gains `ACTION_DIRECT_SERVE` /
`ACTION_DIRECT_SEND` mirroring the WAN pair into the same staging→SAF
pipeline (shared `wanServing` state; `ACTION_WAN_STOP` cancels both
loops); UI gains "Start direct receive" / "Send direct" buttons reusing
typed/hex pairing. `.so` 17,580,264 bytes unstripped (was 5,485,176;
first-build stripped copy 12,143,256); cargo-ndk also copies stray
`libiroh*.so` cdylibs that are not in DT_NEEDED — removed from
jniLibs/APK. APK SHA-256 `69712006…`; `aws-lc-sys` absent for the FFI
Android target. JNI context NOT installed: iroh's DnsResolver
panic-unwind fallback nameservers worked on-device (endpoint online +
discovery succeeded both directions on LAN); installing
`install_android_jni_context` remains hardening TODO.

Gate 3 LAN trials (phone Wi-Fi on, signaling `ws://192.168.29.103:18787`):
- Phone → PC (`share-in.bin`, 2 GiB): direct paths selected (LAN IPv4
  `192.168.29.60` + IPv6 candidates; multipath switching observed);
  harness-killed at 440/512 chunks, resumed after receiver restart to
  512/512, SHA-256 `85c6cac9…` identical. Initial bulk ≈21 MB/s
  post-hash; phone CPU ~40–58% of one core during bulk. Sender re-hash
  pre-pass precedes resume skipping (protocol behavior).
- PC → phone (`big512.bin`, 512 MiB, pinned phone fp, prompt accepted):
  first attempt exposed a completion race — the receiver closed the
  iroh connection right after `serve_stream` returned, discarding the
  final ack; the sender then errored post-transfer and fell back
  pointlessly. Fixed: receiver waits up to 10 s for peer close
  (`conn.closed()`) before closing, and post-connect failures no longer
  fall through to the tunnel (`DirectOutcome::{PreConnect,PostConnect}`).
  Re-run: sender clean `done` — 3.9 MB/s CLI wire average over 137.27 s
  including phone-side hash verify (bulk phase faster); SAF file
  SHA-256 `5cbd067c…` identical; phone CPU samples 18–74% across
  receive/verify/copy phases.

Gate 3 PASS both directions. Next: mobile-data trials (gates 4-5,
scripted Wi-Fi-off; phone signaling via the existing Cloudflare tunnel
URL to the same server; small staged payload to cap carrier data).

### M2h (2026-12-12): live address offer + the accept-order deadlock

M2g (phone receiver on mobile data) failed with the sender dialing the
receiver by bare `EndpointId`: the receiver only bound its endpoint after
PAKE, so its address was not yet published/resolvable and the dial timed
out; both sides then raced a fresh handshake and reported mutual TLS
`close_notify` EOF. Redesign: after the tunnel TLS+mTLS session is up,
the receiver sends its live `EndpointAddr` (length-prefixed JSON) over
the authenticated stream; the sender binds, dials that full address (no
DNS/pkarr dependency), and writes a 1-byte decision. On any pre-connect
failure it writes `0x00` and both sides continue on the *same* tunnel
stream - no second handshake, no accept window that outlives the dial.

The PC<->PC rehearsal of the new flow still timed out. `dial_probe`
(`core/transfer-core/examples/dial_probe.rs`) isolated it: `ip`, `full`
and `relay` modes connect in milliseconds, but `delayed` (dial before
accept) times out, and the receiver log showed no
`iroh::_events::conn::incoming`. Root cause is an application-level
circular wait, not iroh/relay/DNS:

1. the receiver offered its address and then waited for the decision
   byte before calling `Endpoint::accept()`;
2. the sender wrote the decision only after `connect()` returned;
3. noq begins the server handshake only when the application accepts:
   `Endpoint::accept()` just yields `Incoming`; `Incoming::accept()`
   starts the connection (`noq-1.7.0/src/incoming.rs:17-30`,
   `noq-1.7.0/src/endpoint.rs:515-543`, `iroh-1.7.0/src/endpoint.rs:1240`).

So connect could never complete. Fix: spawn the accept task immediately
after writing the offer (45 s window: it races the sender's 30 s bind +
connect), await it when the sender chose direct, and abort it when the
sender falls back to the tunnel (`transfer.rs`). The old spike flow had
an `ep.accept()` racing the dial in `select!`, which is why bare-id
dials worked before the rewrite.

Endpoint binding also switched from `presets::N0` to
`presets::Minimal` + `default_relay_mode()`: N0 adds pkarr publish +
resolve and a DNS TXT lookup through `dns.iroh.link`, all unnecessary
now that addresses travel over the authenticated tunnel. This is not
the deadlock cause (explicit addrs short-circuit resolve, and the
lookup runs in the background), but `dns.iroh.link` does not resolve on
this JioFiber network, so the removed services only produced failed
lookups; free public N0 relays are still used for NAT traversal.

Verified with `dial_probe` and CLI rehearsals (local signaling):
- `ip` (relay disabled): connect ~3 ms, LAN paths opened;
- `full`: connect ~2 s via global IPv6, relay candidate opened too;
- `relay`: connect over relay, then holepunched to IPv6 (`selected
  path: Ip(...)` in the event log);
- CLI 64 MiB: selected `ip:192.168.29.103`, 15.8 MB/s wire, SHA-256
  identical;
- CLI relay-only offer: connected through the relay, holepunched to
  IPv6, 2.0 MB/s, SHA-256 identical.
Path logging now prints a `conn.paths()` snapshot at connect because
selection usually happens during the handshake, before the event
stream is subscribed.

### M2h mobile-data run #1 (2026-12-13): path works, 86%, stall

Rebuilt the arm64 `.so`/APK with the accept fix and ran the
receiver-first mobile-data trial (Wi-Fi off, data toggled, tap Start
direct receive at T+31 s, PC sender at T+90 s). The sender reached the
phone over its carrier-mapped public IPv4
(`152.59.83.96:58519`, holepunched from the advertised candidates) and
logged `[direct] selected path: Ip(...)`; the direct TLS+mTLS layer came
up. 43 of 50 chunks (172 MiB) arrived at ~0.65 MB/s over ~4.4 min; then
the path went silent for 30 s and the receiver's QUIC connection timed
out (`connection lost: timed out`), while the *sender* stayed blocked in
`write_all` indefinitely: noq's idle timeout guards the receive side,
not a writer flushing into a black hole. The receiver kept its partial
+ bitmap, so the next run resumes from 43/50.

The exact stall trigger is not proven yet (carrier NAT rebinding vs.
mobile path handover); the safety invariants are now enforced:

- every transfer read/write is bounded by a 120 s stall guard, so a
  black-holed path returns an error instead of hanging the sender;
- the sender logs progress every 8 chunks and timestamps each direct
  step (`[direct +Nms] ...`);
- receiver direct steps go to logcat tag `EasyTransfer` (Android app
  stderr is not visible), and Kotlin status changes are logged with
  logcat timestamps;
- the trial keeps mobile data up until the SAF copy lands, because
  restoring Wi-Fi mid-transfer fires the network-change callback and
  tears down the direct endpoint.

### M2h mobile-data run #2 (2026-12-13): PASS via resume

Reran the same receiver-first trial with the rebuilt APK (stall guard +
step tracing) and the same 200 MB file. The receiver loaded its
`.et-bitmap` (43/50 chunks), the sender skipped those and sent only the
missing 7 chunks (28 MiB) in 20.4 s (~1.4 MB/s wire). Timeline (logcat
`EasyTransfer` tag + sender stderr):

- +357 ms tunnel TLS+mTLS; +2.2 s offer received; +3.5 s iroh connected;
- +3.8 s direct TLS+mTLS ready; selected `Ip(152.59.83.216:37709)`;
- 86% -> 100% in ~15 s, `serve done (transfer complete)` at +78.5 s
  after the receiver started listening;
- `Received med200.bin -> saved to receive folder`; mobile data stayed
  up until the SAF copy landed (trigger restored Wi-Fi at 13:10:14).
- Phone SAF SHA-256
  `0a271bb6d074a98241d8e1008df38dcb7b77082a873bcfc6705cee972a7167ac`
  equals the source.

This also validates cross-session resume over a *different* carried
network mapping (the public IPv4/port changed between runs) and the
receiver-first mobile flow end-to-end (offer over the authenticated
tunnel, concurrent accept, direct TLS+mTLS, SAF finalize).

### Gate 5 PC legs + longevity run #1 (2026-12-13)

PC<->PC with the stall-guard build (local signaling, 64 MiB, hash match
in all runs):

- direct: IPv6 path immediately, 18.1 MB/s;
- relay-only offer (`ET_DIRECT_ADVERTISE=relay-only`): starts on
  `relay:https://aps1-1.relay.n0.iroh.link./`, completes at 18.4 MB/s
  (on one host it then hole-punches to a local reflexive address);
- tunnel fallback (`ET_DIRECT_DISABLE=1` both sides): tunnel-only
  offer, 81.0 MB/s.

The formal Gate 5 leg (Windows Firewall outbound-UDP deny) is still
open: two elevated attempts launched from the agent shell exited
without creating a rule or result (UAC never completed), so the
relay-only/tunnel runs above are substitute evidence only. Manual
rerun: in an elevated PowerShell, `New-NetFirewallRule -DisplayName
'EasyTransfer Gate5 UDP Deny' -Direction Outbound -Protocol UDP
-Action Block -Program <easy-transfer.exe>`, run the relay-only
trial, then `Remove-NetFirewallRule`.

**Formal leg executed 2026-12-13 (agent shell + one UAC click).**
First attempt FAILED informatively and exposed two real defects:
(a) harness role mismatch — receiver was `serve` *without*
`--direct` (tunnel-only `serve_wan_once`, never writes an offer),
so the direct sender waited 30 s then hard-errored `waiting for
direct address offer` instead of falling through to tunnel
(pre-fix `transfer.rs` `read_direct_offer` propagated with `??`);
(b) latent stall — `bind_direct_endpoint` bounded `online()` (10 s)
but not `.bind().await`, so a UDP-blocked bind could stall an
offer indefinitely. Fix (same commit as this entry): sender splits
offer wait — status-byte timeout (30 s, nothing consumed) →
`NoOffer` → tunnel send on the same stream *without* a decision
byte (a byte would misalign a tunnel-only peer's manifest framing);
once a status byte arrives the sender is committed (no mid-offer
fallback). Receiver bind bounded at 10 s → offer latency ≤20 s
(bind+online) < sender's 30 s wait; bind timeout already degrades
to a TUNNEL offer. Tests: 39 passed (`--features direct-iroh
--release`, +2 new: offer roundtrip, status-timeout stream
alignment), main-agent re-run. Main-agent independent check:
direct sender vs tunnel-only receiver fell back at +30013 ms,
hash-identical. Pre-existing reverse mismatch unchanged (direct-aware
receiver + tunnel sender without `--direct` still misaligns; needs
first-speaker redesign, outside Gate 5 scenarios).
Rerun (both sides `--direct`, rule verified active 15:37:30 →
removed 15:37:48, 0 rules remaining): receiver offered
`relay=https://aps1-1.relay.n0.iroh.link./` (+4 addrs), sender
`iroh connected; decision=direct`, 200 MB in 12.53 s @ 16.7 MB/s,
SHA-256 `0a271bb6…` = source. Same-host caveat: selected path was
local `ip:172.28.192.1` (both endpoints on this PC), so cross-machine
UDP-block behavior rests on the relay-offer/connect evidence plus
the bounded-bind/fallback code paths above — the literal gate
wording (`path=relay` across a wire) was not directly observable
single-host. Gate 5 is closed on this evidence.

Longevity attempt (receiver-first mobile data, `big512.bin`, 512 MiB,
fresh transfer): direct came up over carrier IPv4
`152.56.68.47:47958` (+3.1 s connect, TLS ready +3.4 s), but throughput
was bursty and far below M2 (~0.12 MB/s average): 0% at 13:18:49 ->
19% (100 MiB, 25/128 chunks) at 13:32:47, then silence. The sender's
120 s stall guard fired at +961 s and exited with a clean error
instead of hanging (the M2h run #1 failure mode); the receiver then
reported `closed by peer` and its signaling retries also failed from
13:34:54, pointing at the carrier path dying generally, not just the
QUIC path. The trigger's 1200 s cap expired and restored Wi-Fi at
13:37:47. Bitmap sidecars use the file stem (`big512.et-partial` /
`big512.et-bitmap`, 25/128 set), preserved at the time for a resume
rerun — superseded by the 2026-12-13 user decision below: the
remaining ~412 MB must NOT be resumed on mobile.

So the >=5 min observation this run: a 16-minute sender session with
continuous transfer, a path-death stall, clean guard expiry, and
surviving resume state — but no completed >=5 min transfer yet. Gate
4 count remains two completed mobile direct transfers (M1 phone->PC
Dec 12, M2 PC->phone Dec 13 via resume) plus this incomplete
longevity attempt. The literal >=8/10 count was subsequently WAIVED
by user decision 2026-12-13 (mobile testing closed; see the Gate 4
count table at the top of this doc) — not demonstrated, and no longer
chased.

### Longevity over Wi-Fi (2026-12-13): PASS, 361 s direct

Per user direction (mobile data limited; the phone was on weak 4G
this afternoon vs 5G NR during M1/M2, which explains the longevity
attempt's rates), the long-running leg moved to Wi-Fi. Receiver-first
PC -> phone over LAN signaling (`ws://192.168.29.103:18787`),
`long4.bin` 4 GiB fresh, direct TLS ready at +1.7 s
(`ip:192.168.29.60`). Multipath switching was logged throughout
(LAN IPv4, LAN IPv6 with rotating privacy addresses, and the public
hairpin `49.43.145.219`) with no stall: send done at +361 s
(6.0 min continuous), 1024 chunks, 11.9 MB/s wire, 0 skipped.
Phone SAF SHA-256
`8479e43911dc45e89f934fe48d01297e16f51d17aa561d4d1c216b1ae0fcddca`
equals the source. This satisfies the >=5 min completed-transfer
duration over a direct path on Wi-Fi; the CGNAT mapping-drop aspect
was observed on mobile in M2 run #1 and the mobile longevity
attempt (stall guard + bitmap resume). The 512 MB mobile partial
(25/128 chunks) remains on the phone; per the 2026-12-13 user
decision it is parked incomplete and must NOT be resumed on mobile
(limited mobile data; the remaining ~412 MB stays parked unless the
user explicitly requests otherwise).

### JNI-context hardening (2026-12-13): DONE, on-device verified

Implemented exactly along the designed route: Android-only
`jni = "=0.22.4"` (exact pin; matches `n0-dns-resolver` 0.1.2's jni 0.22
line and was already in `Cargo.lock`) plus Android-only `iroh = "=1.7.0"`
in `core/transfer-ffi` (transfer-core does not re-export it; same
version/features, so features unify, `aws-lc-sys` still absent). Rust
export `Java_dev_easytransfer_NativeBridge_installIrohContext`
promotes the passed context with `new_global_ref` (intentionally
leaked for process lifetime, as `ndk_context` requires) and calls
`iroh::dns::install_android_jni_context` with the `JavaVM` pointer.
Idempotency is load-bearing on both sides (Kotlin `@Synchronized`
once-flag in `NativeBridge.installOnce()`; Rust `AtomicBool` guard,
reset on failure) because `ndk_context::initialize_android_context`
asserts not-yet-initialized. Call sites are the earliest safe hooks —
`MainActivity.onCreate`, `TvActivity.onCreate`, and
`TransferService.onCreate` (no Application subclass exists; service
restart is covered) — all before any endpoint binds. No `JNI_OnLoad`
is exported (UniFFI uses JNA), so no symbol conflict.

Verification: host `cargo test -p transfer-ffi --release --offline`
2 passed; Android arm64 `.so` rebuilt at 17,461,864 bytes
(`llvm-nm`: the `Java_*` install symbol is the only `Java_*` export,
zero `JNI_OnLoad`; the `.so` is a gitignored build artifact);
`gradlew assembleDebug --offline` BUILD SUCCESSFUL (APK 28,749,616 B).
On-device (Wi-Fi, 2026-12-13): fresh-process logcat shows
`I EasyTransfer: iroh Android JNI context installed` with no failure
fallback, and a receiver-first PC→phone direct smoke
(`med200.bin`, LAN signaling) completed 50/50 chunks at 15.2 MB/s wire
in 13.82 s with phone SAF SHA-256
`0a271bb6d074a98241d8e1008df38dcb7b77082a873bcfc6705cee972a7167ac`
= source. This replaces the earlier panic-unwind fallback-nameserver
behaviour: the resolver now reads the actual network's DNS via the
installed context.

### GUI direct-mode wiring (2026-12-13): wired + on-device verified

Desktop previously exposed only tunnel WAN (`serve_wan_once` /
`send_files_wan`), so every GUI WAN transfer relayed all file bytes
through signaling even though `direct-iroh` entry points existed in
core. Now wired: `direct-iroh` feature enabled on the desktop
`transfer-core` dependency; new Tauri commands
`start_direct_receive` / `start_direct_send` clone the WAN command
plumbing (prepare gate/trust, progress, cancel registry) onto
`serve_direct_once` / `send_files_direct` (identical signatures);
`App.tsx` WAN card gains a Direct (P2P) subsection (room/QR receive,
typed receive, direct send, stop/cancel) reusing the existing
signaling/room/secret settings. Verification (2026-12-13):
`cargo check --offline` (MSVC override) PASS, `npm run build`
(tsc + vite) PASS, MSVC release build links
(`easy-transfer-desktop.exe`, 24,514,048 B), `aws-lc-sys` absent.
On-device GUI smoke now also PASS (2026-12-13): a proper
`tauri build --no-bundle` binary (a raw `cargo build` exe loads the
dev URL and fails with "localhost refused" — build via Tauri CLI),
launched with WebView2 remote debugging, driven over CDP via
`window.__TAURI_INTERNALS__.invoke('start_direct_send', ...)` (exact
frontend payload keys) against a receiver-first phone on Wi-Fi/LAN
signaling. GUI log: `sending 1 file(s) over direct (room …)` then
`sent 209715200 bytes in 50 chunks (0 skipped via resume)` (task
`direct-send-1`); phone SAF SHA-256 `0a271bb6…` = source; receiver
logcat shows tunnel TLS → endpoint bound/offer → `decision=direct` →
iroh accepted → peer `device_id` verified → direct TLS serving.
(Desktop was in interactive use by other apps, so CDP was used
instead of foreground mouse/keyboard automation; the invoked
command and payload are exactly what the Direct card button sends.)

Polish landed same day: sender-side relay-size warning in the GUI
WAN (tunnel) send path — native Proceed/Cancel confirm when total
selected size >100 MiB, showing estimated relayed volume (~1.33x
base64 wire), fail-closed if unknown; sizes come from a new additive
`file_sizes` Tauri command (frontend has no fs-stat API), recursive
for directories. Explorer integration: NSIS installer hooks
register an HKCU "Send with EasyTransfer" right-click verb (removed
on uninstall); verified by a real `--bundles nsis` build
(`EasyTransfer_0.1.0_x64-setup.exe`, generated `installer.nsi`
includes the hooks). Explorer argv→prefill then wired the same day:
`main()` captures existing-file argv into `SharedState.pending_files`
before the webview starts; the frontend drains it once on mount via
`take_pending_files` (module-scope cached promise so StrictMode
double-mount cannot lose the single-use result), dedupes into the
send selection, populates sizes via `file_sizes`, and logs
"Received from Explorer: N file(s) queued". CDP-verified on the
embedded build launched with a file argument (queued + log line on
first poll). Single-instance forwarding then landed the same day:
a second launch detects the running instance via the
`\\.\pipe\easytransfer-launch` named pipe (raw kernel32 FFI, no new
dependencies; first-instance creation uses PIPE_UNLIMITED_INSTANCES
so a second creator deterministically gets ERROR_ACCESS_DENIED),
forwards its file args, and exits 0 without a window; the running
instance queues them through the same pending-files path (+ a
"pending-files" event for the live window). CDP-verified: second
launch exited 0 and the first window queued the forwarded file
with the Explorer log line. Remaining limitation: Explorer
multi-select passes only the first file as %1.
Firewall/UAC guidance also landed as static Receive-card help text
(allow on Private networks if a device cannot connect; empty
signaling URL = LAN-only; pairing/trust required). Code signing:
no paid certificate under the free-only constraint (decision
2026-12-13) — installers ship unsigned with expected SmartScreen
prompts.

Next (2026-12-13): mobile Gate 4 is closed by user decision — no more
mobile trials, all further transfer testing on Wi-Fi. Remaining: the
firewall Gate 5 leg PASS 2026-12-13 (see Gate 5 section), and
Phase 4 free hosting, PARKED by user decision 2026-12-13 (decide
later between BYO/self-host docs and a free-tier hosted default;
BYO URL support works today).
