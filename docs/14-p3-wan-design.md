# 14 — P3 WAN design (spike synthesis, 2026-12-11)

Status: **Phases 0-2 code implemented 2026-12-12** (Phase 0: transport
trait, engine identity, LAN mTLS pinning, trust migration; Phase 1:
signaling server, SPAKE2 pairing, AEAD tunnel, CLI WAN — 2 GB
hash-verified + kill/resume over tunnel; Phase 2: Android/GUI WAN
shells with room+typed pairing). **Official 5G gate attempted twice, not
yet passed:** phone on mobile data reached the GUI over the internet
(register → SPAKE2 → tunnel → mTLS → manifest → trusted auto-accept all
worked in both attempts), but bulk throughput through the free
Cloudflare quick tunnel measured ~0.2-0.4 MB/s (byte-rate bound,
confirmed PC-side; plain HTTP through same tunnel ~1 MB/s). Attempt #1
(aborted at ~5%) also hit a full PC disk. Tunnel frames were enlarged
32 KiB → 240 KiB (server frame cap 1 MiB) and the phone `.so` rebuilt
between attempts. Attempt #2 (rebuilt APK, GUI typed pairing, phone
auto-accepted at 15:09) collapsed further on the phone leg: 6/512
chunks in ~5 min, then 2 chunks in the next ~4 min (~0.03 MB/s);
aborted by stopping the GUI, receiver partial deleted. The phone-doze
hypothesis was checked and not supported: `TransferService.acquireLocks()`
runs on every `onStartCommand` and holds PARTIAL_WAKE_LOCK + Wi-Fi lock
until `onDestroy`; phone-leg root cause remains unproven (quick-tunnel
throttle + mobile variance suspected). **Decision 2026-12-12 (user,
option 2):** accept the gathered evidence — internet path proven
end-to-end, bulk completion already proven over the tunnel locally
(Phase 1: 2 GB hash-identical + kill/resume at 39 MB/s loopback) — and
proceed to Phase 3 without completing the 2 GB-over-mobile run; bulk
completion is deferred to the Phase 4 VPS relay (direct, no
quick-tunnel throttle) and is non-blocking. Phase 3 spike synthesized
2026-12-12 (`docs/15-p3-phase3-spike.md`): spike-first iroh (`tls-ring`,
presets::N0 trials) behind the trait, gated on Android build + PC↔PC +
phone-mobile ≥10-trial path logging (PC already has global IPv6 —
phone mobile IPv6 probe is decision-critical); raw quinn = benchmark
only; WebRTC+TURN preserved fallback and forced for P4 browser. Phase 4
not started. Spike gates 1-2 passed 2026-12-12 (PC<->PC 512 MB @ 87 MB/s
hash-identical via direct path after 0.2 s relay start; Android arm64
tls-ring build clean, aws-lc absent — `docs/15` execution log). Engine integration spike done 2026-12-12 (feature `direct-iroh`, CLI
`--direct` PC<->PC incl. tunnel fallthrough, 37 core tests). FFI/Android + LAN gate-3 trials done 2026-12-12 (both directions
hash-identical over direct; receiver-close race found and fixed).
Next: mobile-data trials (gates 4-5). Synthesized
from three parallel read-only spike reports (transport/NAT, pairing/crypto,
signaling/engine) grounded in the current code and `docs/04`, `docs/06`,
`docs/protocol.md`, `docs/13`. Where the spikes disagreed, the adopted
decision is stated and the alternative recorded. This doc supersedes the
WAN parts of `protocol.md` §4 and `06-transfer-protocol.md` Crypto as the
current plan; those remain the historical design targets.

Phase 3 status (2026-12-13): **M2 mobile-data direct gate PASSED.**
Phone receiver-first (Wi-Fi off, mobile data), PC sender dialed the
offered carrier-IPv4 candidate, direct TLS+mTLS came up, and the
transfer completed 200 MB hash-identical after resuming 43/50 chunks
from the previous stalled run (28 MiB in 20.4 s, ~1.4 MB/s). Endpoint
binding uses `presets::Minimal` + `default_relay_mode()` (no
pkarr/DNS discovery; live addresses travel over the authenticated
tunnel, public N0 relays retained for NAT traversal). Gate 5 PC legs
pass with the stall-guard build (direct IPv6 18.1 MB/s, relay-only
18.4 MB/s, tunnel fallback 81.0 MB/s, all hash-identical); the formal
firewall UDP-deny leg remains open (elevated attempts from the agent
shell never completed UAC). The 512 MB longevity attempt (2026-12-13)
established the direct carrier path but stalled at 19% after ~14 min
of slow bursty transfer; the 120 s stall guard exited cleanly and the
receiver bitmap (25/128 chunks) survived for resume. The >=5 min
completed-transfer leg then passed over Wi-Fi (4 GiB direct LAN,
361 s, 11.9 MB/s, hash-identical; mobile data is limited and the
phone was on weak 4G vs 5G for M1/M2). Remaining: more alternating
mobile trials toward Gate 4's >=8/10 when 5G returns (small
payloads), manual firewall leg.

P3 gate (unchanged, `12-roadmap.md`): **phone on 5G → laptop on home
Wi-Fi, 2 GB, end-to-end, works with UDP blocked.**

## Decisions

- **D1 — Engine-owned device identity.** One Ed25519 identity per device,
  generated/persisted by `transfer-core` (`crypto/identity.rs`); shells pass
  only a `data_dir`. No static X25519 key in v1 (no flow needs one; defer to
  link-upload). Fingerprint = `hex(SHA-256(cert DER))`; `device_id` =
  `b64url(SHA-256(pubkey))` for signaling routing. Both derive from the same
  keypair (cert embeds the identity pubkey).
- **D2 — X.509 self-signed certs (rcgen), generated once and persisted**
  (random serial ⇒ must not regenerate per boot). mTLS with a custom
  pinning verifier: pin = SHA-256(end-entity DER), constant-time compare;
  TLS 1.3 signature verification must delegate to the provider against the
  presented SPKI (never `assertion()` without delegating). No
  `NoCertificateVerification`, ever.
- **D3 — LAN gets TLS first.** Wrap existing TCP in `tokio-rustls` (ring
  provider; pin `default-features=false, features=["ring"]` everywhere to
  avoid aws-lc-rs on Android NDK). No plain-TCP fallback on port 53317
  (downgrade oracle); dev-only `--allow-plain-lan` on loopback. Trust moves
  from the manifest string to the **handshake-authenticated** fingerprint
  at the existing prepare gate; `sender_fingerprint` becomes display-only.
  This closes shipped risk #13-11 (spoofable trust) and its stack is reused
  by every later WAN transport.
- **D4 — Old trust is invalidated, not migrated.** Today's fingerprints are
  unauthenticated strings with no key material behind them; mapping them
  forward would let a LAN attacker inherit trust at upgrade time. One-time
  re-prompt per device, communicated honestly (pre-release installs).
- **D5 — Signaling: axum WebSocket single binary** (`wss://<host>/v1/ws`),
  in-memory presence, JSON messages. Protocol is plain WS/JSON with no
  hosting-specific features so a Cloudflare Workers/DO port stays a drop-in
  later. Default endpoint = dev-operated reference instance (compile-time
  default, runtime-overridable BYO URL, validated via `GET /v1/info`;
  empty URL = LAN-only mode). TURN credential minting sits behind a
  `TurnMinter` trait (Cloudflare impl later; coturn-HMAC impl for BYO).
- **D6 — WAN v1 transport is an E2E AEAD tunnel relayed by signaling**
  (not WebRTC, not splice): SPAKE2-established keys carry ChaCha20-Poly1305
  tunnel frames with our existing length-prefixed framing inside; relay
  sees ciphertext + metadata only. This passes the P3 gate deterministically
  (both sides dial out over TCP/WSS; CGNAT and UDP-block irrelevant),
  reuses framing byte-for-byte, and needs no ICE debugging. Cost: relay
  bytes flow through the VPS — acceptable at solo scale on flat-bandwidth
  hosting; a dedicated splice relay or direct transport replaces it later
  (see D8). Rejected for v1: WebRTC-first (ICE likely lands on TURN anyway
  over 5G CGNAT while paying full complexity), homegrown QUIC hole-punching
  (4–8+ weeks, reinventing MagicSock).
- **D7 — Pairing: QR primary (128-bit secret), typed fallback =
  6-digit routing code + word phrase.** SPAKE2 passwords are never a
  6-digit code (19.9 bits; if the room id were derived by hashing it, the
  server could enumerate 10^6 and MITM — the croc lesson). Routing and
  secrecy are separate values; the server never sees the phrase or any hash
  of it. Attempt burning (≤3 failed confirmations, endpoint-enforced)
  bounds online guesses. Fixed PAKE group/constants from the crate, never
  peer-supplied (CVE-2021-31603 class); identities bound to device
  pubkeys; confirmation tags both directions before any manifest byte.
- **D8 — Direct P2P is a later, evidence-gated decision.** After the tunnel
  v1 passes the gate, spike QUIC (`quinn` dialed direct/iroh-style) vs
  WebRTC+TURN on the real 5G↔home path and pick by measured success +
  throughput + phone CPU. Browser receiver (P4) forces WebRTC eventually
  regardless; its SDP fingerprint must be covered by the device-key
  signature from pairing (standard WebRTC MITM footgun otherwise).
2026-12-12 spike outcome: `docs/15-p3-phase3-spike.md` (iroh-first gated
spike; WebRTC fallback preserved).
- **D9 — Transport trait refactor first (Phase 0).** Decouple
  `handle_conn(TcpStream)` → `serve_stream(BoxedStream, ConnMeta, …)` and
  generalize send addressing to `PeerTarget::{LanAddr, Wan}`. Manifest /
  bitmap / resume logic unchanged. Same pass: stable `transferId` and
  bitmap binding to `{sender_fp, transferId, size, chunk_hashes}` (risks
  #12 in `13-risks.md` — load-bearing once resume crosses networks).
- **D10 — Key storage:** v1 = app-private file (Android `filesDir` +
  `allowBackup=false` manifest fix; Windows DPAPI Current-User wrap;
  `0600` elsewhere). Hardening (Android Keystore AES-GCM wrapped seed via
  shell protector callback; iOS Keychain in P5) is P3.1 polish, not a v1
  blocker. Corrupt identity file ⇒ fail closed, never silent regenerate.

## Architecture (target)

```
 Android (Kotlin)      Desktop (Tauri/React)       CLI
        │ UniFFI              │ commands/events          │
        └──────────┬──────────┴──────────────────────────┘
                   ▼
        transfer-core
 ┌──────────────────────────────────────────────────────────────┐
 │ discovery.rs   LAN producers (unchanged semantics)           │
 │ signaling.rs   WS presence/pairing client ──► UnifiedPeer    │
 │ identity.rs    Ed25519 load-or-create, device_id, fingerprint│
 │ crypto/        pinning verifier, trust store, SPAKE2, AEAD   │
 │ transport.rs   LanTcpTls | WanTunnel | (later) WanP2p        │
 │   dial(target) ladder ─► BoxedStream ─► serve_stream()       │
 │   manifest/bitmap/resume logic UNCHANGED inside serve_stream │
 └──────────────────────────────────────────────────────────────┘
        │ wss://…/v1/ws (presence, rooms, invites, tunnel frames)
        ▼
 signaling server (axum): registry / rooms / TurnMinter (later)
```

## Signaling protocol (v1 sketch)

Envelope `{v:1, id?, type:"…"}` JSON text frames, max 64 KiB.
Auth: server sends `challenge` nonce on connect; client registers with
Ed25519 signature over `nonce|device_id|alias|ts` (replay- and
impersonation-proof; no bearer tokens in v1 — the WS connection is the
session). Key ownership ≠ personhood: TURN creds (when TURN exists) are
minted only after peer accept, short TTL, rate-limited, with a global
budget kill-switch (risk #4).

Messages: `register`/`registered`, `ping`, `lookup`→`presence`,
`pair-request`→`session-invite`→`pair-accept`/`pair-reject`,
`create-room`/`join-room` (room keyed server-side only by a random routing
id, TTL ≤10 min, max 2 members), tunnel frames (`tunnel-data` opaque
blobs once SPAKE2 completes), `session-close`, `error{code}`.
REST: `GET /health` (exists), `GET /v1/info` (version, TURN mode, caps —
BYO validation). Filenames/manifests never touch signaling.

## Pairing flows

**QR (primary).** QR v2 payload:
`{v:2, name, room:<128-bit b64url routing id>, secret:<128-bit b64url>,
pk:<host Ed25519 SPKI b64>, fp:<host cert fp>, sig_url}`.
Host registers the room (5-min TTL) and shows QR → joiner scans, connects
to the room → SPAKE2 (password = domain-separated secret; identities =
device pubkeys) → key confirmation (HKDF + HMAC over transcript) → each
side signs `transcript || peer_pk || own_pk` (joiner verifies host against
QR-pinned `pk`; signaling MITM cannot substitute the host) → AEAD tunnel →
manifest gate inside the tunnel (TOFU prompt for unknown joiners; trusted
auto-accept keys on authenticated identity).

**Typed (no camera).** Host shows two independent values: a 6-digit
**routing** code (server-visible by necessity, single-use, 5-min TTL) and
a **word phrase** (5 EFF-long = 64.6 bits, or 6 EFF-short = 61.9 bits for
TV remotes). Joiner enters both; SPAKE2 password = normalized phrase.
≤3 failed confirmations burn the issuance (endpoint-enforced). Entropy
context: 6 digits = 19.9 bits (routing only), 6-char code ≈ 31 bits
(routing only), QR secret = 128 bits, phrases as above. A server-issued
6-digit-only mode is **not shipped** (server knows it by construction);
an optional ZRTP-style SAS compare display is documented, not relied on.

Crate picks (spike-verified where noted): `rustls`+`tokio-rustls` (ring),
`rcgen` 0.14, `ed25519-dalek` v3, `spake2` 0.4.0 **pinned** (RustCrypto;
unaudited + not constant-time per its own docs — accepted for ephemeral
machine-generated passwords; freeze golden test vectors, verify its
confirmation behavior in the Phase-1 spike), `hkdf`/`sha2`/
`chacha20poly1305`, `subtle`/`zeroize`. Alternatives (`pakery-spake2`,
`keyring` v4) noted as revisit-later, not v1.

## Phased plan (solo estimates; gates in bold)

| Phase | Content | Size | Gate |
|---|---|---|---|
| 0 | Transport trait refactor + stable `transferId` + bitmap binding; identity module + storage; LAN mTLS/pinning; trust migration (invalidate old stores); QR v2 pinning in CLI/GUI/Android scanner+TV | M (~1.5–2 wk) | All existing LAN tests/send flows green over TLS; spoofed-fp auto-accept impossible (test); Android arm64 `ring` build proven day 1 |
| 1 | Signaling v1 (WS register/presence/rooms, rate limits, `/v1/info`) + SPAKE2-QR pairing + AEAD tunnel; CLI↔CLI WAN over two networks (home Wi-Fi vs phone hotspot) | M (~1.5–2 wk) | **P3 gate rehearsal**: 2 GB, hash-identical, UDP-blocked irrelevant (TCP/WSS), resume after kill |
| 2 | Android WAN (FFI + FGS second loop, identity/keystore-wrap v1 file storage), desktop WAN UX (unified picker, invite prompt, relay-size warning, BYO URL settings), typed-code flow | M (~1.5 wk) | **Official P3 gate**: phone on 5G (Wi-Fi off) → laptop home Wi-Fi, 2 GB E2E |
| 3 | Direct-transport spike decision: QUIC-direct (`quinn`/iroh-style) vs WebRTC+TURN (Cloudflare TURN minting) measured on 5G↔home ≥10 trials; ship winner behind transport trait | S spike + M build | Logged path type + throughput + phone CPU per combo; no population claims from n=1 carrier |
| 4 | Harden/deploy: reference signaling instance, budget alerts/alerting, abuse tuning, alpha release artifacts update | S | Public endpoint survives rate-limit/flood smoke tests |

Realistic total to gate: **4–6 weeks solo** (roadmap's 3–4 assumed
WebRTC works first try). Reused unchanged throughout: manifest/bitmap/
resume/hash logic, prepare gate, LAN discovery, shell prompts/UI patterns.

## Validation plan (one PC + one phone, no emulator)

Loopback PC↔PC (regression + kill-at-60% resume <2 s gate) → LAN
PC↔phone Wi-Fi A/B vs `iperf3` ceiling (≥85% gate still open, `04`) →
true WAN: phone mobile data (Wi-Fi off) ↔ home PC, candidate/path logging,
steady-state MB/s excluding hash pre-pass, phone CPU via `adb shell top`,
2 GB hash-verified both directions → UDP-blocked leg (firewall deny) →
loss (clumsy 1–3% + 100 ms, PC leg) and Wi-Fi↔5G mobility (QUIC candidate
only) → screen-off/doze receive (FGS already verified LAN). Success =
logged path type + throughput per network combo over ≥10 trials; one
carrier proves the gate, not population NAT success rates.

## Risks and open spikes

- **S1 (build):** rustls+ring+rcgen on `arm64-v8a` via cargo-ndk; audit
  `cargo tree -i aws-lc-sys` empty. webrtc/quinn-udp Android spikes only
  if Phase 3 reaches them.
- **S2 (crypto):** pinned `spake2` 0.4.0 confirmation semantics + golden
  vectors (wrong password ⇒ fail; MITM with different password ⇒ tags
  differ). Peer-supplied group constants must be impossible by construction.
- **S3 (relay cost):** signaling-relayed tunnel bytes on flat VPS vs
  per-GB cloud; TURN (Phase 3+) $0.05/GB beyond 1,000 GB/mo free, no hard
  stop — session-count caps + daily budget kill-switch + in-app relay-size
  warning. Server cannot meter TURN bytes; monitor the provider.
- **S4 (abuse):** open signaling invites relay/tunnel abuse by anyone with
  a keypair. Mitigations: pairing-bound sessions only, rate limits,
  block lists. A public endpoint is an ops commitment, not just code.
- **S5 (identity migration):** one re-prompt per trusted device; TV
  auto-accept returns after re-trust. LAN discovery announces remain
  unauthenticated (DoS/wasted-tap only after pinning; cannot impersonate
  pinned devices).
- **S6 (mobile reality):** WAN receive needs the app/service alive and
  registered; offline = honestly unreachable (no push wake-up in v1).
  iOS will be foreground-only.
- **Deferred:** static X25519 (link-upload), raw-pubkey TLS, LocalSend-v2
  TLS interop, cert rotation UX, identity backup/export, browser PAKE
  interop (P4), metadata padding, post-quantum (track rustls provider
  defaults; don't block).
