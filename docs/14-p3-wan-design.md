# 14 — P3 WAN design (spike synthesis, 2026-12-11)

Status (2026-12-13): **Phases 0–2 code implemented 2026-12-12; Phase 3
complete and `iroh` adopted as primary (adoption decision below; full
evidence/log in `docs/15-p3-phase3-spike.md`).** Phase 0: transport
trait, engine identity, LAN mTLS pinning, trust migration. Phase 1:
signaling server, SPAKE2 pairing, AEAD tunnel, CLI WAN — 2 GB
hash-verified + kill/resume over tunnel (39 MB/s loopback). Phase 2:
Android/GUI WAN shells with room+typed pairing. The official 5G gate
over the free Cloudflare quick tunnel was attempted twice: register →
SPAKE2 → tunnel → mTLS → manifest → trusted auto-accept all worked
both times, but bulk throughput was byte-throttled (~0.2–0.4 MB/s
PC-side/WSS, plain HTTP ~1 MB/s through the same tunnel; attempt #1
aborted at ~5%, also hitting a full PC disk; attempt #2 with 240 KiB
frames collapsed to ~0.03 MB/s on the phone leg — 6/512 chunks in
~5 min, then 2 in ~4 min; the phone wake lock was held throughout, so
doze was ruled out). Decision 2026-12-12 (user): accept that
internet-path evidence — bulk completion already proven over the
tunnel locally — and proceed to Phase 3 without completing the
2 GB-over-mobile run. Phase 3 spike/integration (2026-12-12–13;
synthesis in `docs/15-p3-phase3-spike.md`): Gates 1–2 PASS (PC↔PC
512 MB @ 87 MB/s hash-identical, direct path selected 0.2 s after relay
start; Android arm64 `tls-ring` build clean, aws-lc absent); engine
integration spike done 2026-12-12 (feature `direct-iroh`, CLI
`--direct` PC↔PC incl. tunnel fallthrough, 37 core tests); Gate 3 LAN
PASS both directions (2 GiB phone→PC with kill/resume; 512 MiB
PC→phone). M1 PASS phone→PC 200 MB over mobile data (2026-12-12). M2
PASS PC→phone 200 MB over mobile data (2026-12-13) after cross-session
resume 43/50 → 50/50 chunks — the first run stalled on carrier-path
silence; the sender 120 s stall guard + direct step tracing are now in
the build. The 512 MB mobile longevity attempt is INCOMPLETE: direct
carrier-IPv4 path up, ~100 MiB (25/128 chunks) in ~14 min at
~0.12 MB/s on weak 4G, then the path died; stall guard fired cleanly,
bitmap preserved (stem sidecars `big512.et-partial`/`big512.et-bitmap`);
the remaining ~412 MB must NOT be resumed on mobile (user decision
2026-12-13: limited mobile data). Wi-Fi longevity PASS: PC→phone
4 GiB `long4.bin` direct LAN, 361.23 s (≥5 min), 11.9 MB/s, 1024
chunks, SAF SHA-256
`8479e43911dc45e89f934fe48d01297e16f51d17aa561d4d1c216b1ae0fcddca` =
source (duration evidence, not a mobile Gate 4 trial). Gate 5 PC legs
PASS with the stall-guard build (direct IPv6 18.1 MB/s, relay-only
18.4 MB/s, tunnel fallback 81.0 MB/s, all hash-identical); the formal
firewall UDP-deny leg is still OPEN/manual (elevated attempts from
the agent shell never completed UAC; manual commands in `docs/15`).
**Gate 4 closed by user decision 2026-12-13: mobile 5G/4G testing is
CLOSED — tested properly, no more mobile trials, all further transfer
testing on Wi-Fi only. The literal ≥8/10 count (achieved: 2 completed
mobile direct transfers + 1 incomplete longevity attempt) and the
"2 GB over mobile" gate are WAIVED by that decision.** Phase 4 is not
started: its hosting shape is a pending free-tier/self-host (BYO)
decision under the free-only constraint below — no paid hosting is
planned — and the public hosted default was PARKED by user decision
2026-12-13 (decide later; BYO URL support unchanged meanwhile). The
BYO path itself is DONE: self-host guide `docs/17-self-hosting.md`
(+ `server/signaling/README.md`) landed 2026-12-13. JNI-context hardening
(`install_android_jni_context` via the Android-only `jni` 0.22.4 crate +
Application-context global ref from Kotlin `NativeBridge`) is DONE
and on-device verified 2026-12-13 (logcat "iroh Android JNI context
installed"; Wi-Fi direct smoke PASS, 15.2 MB/s, hash-identical).
GUI direct-mode commands are wired and on-device verified
(2026-12-13: `start_direct_receive`/`start_direct_send` + Direct
(P2P) card, `direct-iroh` enabled for desktop; GUI↔phone Wi-Fi
smoke PASS via CDP-driven `tauri build` binary, phone SAF
SHA-256 identical, receiver direct steps logged. Sender-side
relay-size warning and Explorer verb also landed 2026-12-13.)

**Adoption decision (2026-12-13): iroh PRIMARY behind the
`BoxedStream`/`ConnMeta` seam** (feature `direct-iroh`; current
binding `presets::Minimal` + `default_relay_mode()`, no pkarr/DNS
discovery — the earlier `presets::N0` spike preset is trial shape
only; public N0 relays are retained for NAT traversal; live
`EndpointAddr` exchanged inside the authenticated SPAKE2 tunnel;
1-byte direct/tunnel decision; concurrent `accept()` fix; inner mTLS
overlay; pubkey-verified peer). Signaling tunnel stays the final
fallback rung. WebRTC+TURN is the preserved fallback and remains
P4-forced for the browser receiver, but is weakened by the free-only
constraint (Cloudflare TURN reportedly needs a billing card), which
strengthens iroh-primary. Free-only is hard: no paid services or
cards, no iroh Pro, and the user declined Tailscale. Synthesized from
three parallel read-only spike reports (transport/NAT, pairing/crypto,
signaling/engine) grounded in the current code and `docs/04`,
`docs/06`, `docs/protocol.md`, `docs/13`. Where the spikes disagreed,
the adopted decision is stated and the alternative recorded. This doc
supersedes the WAN parts of `protocol.md` §4 and
`06-transfer-protocol.md` Crypto as the current plan; those remain the
historical design targets.

P3 gate (original wording, `12-roadmap.md`): **phone on 5G → laptop on
home Wi-Fi, 2 GB, end-to-end, works with UDP blocked.** As of
2026-12-13 the ≥8/10 mobile count and the 2 GB-over-mobile parts are
waived/closed by the user decision above; the UDP-blocked part remains
open only as the formal Gate 5 firewall leg.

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
