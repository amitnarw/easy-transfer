# EasyTransfer

Send any file, any size, to any device — same Wi-Fi or not. If it drops, it resumes. If it's a TV, it works with the remote.

**One Rust engine** (discovery · protocol · chunking · resume · hashing · crypto)
linked in-process into **Kotlin/Compose** (Android, Android TV, later iOS)
and **Tauri + React** (Windows, macOS, Linux). Headless CLI included.

> New here? Read `docs/00-overview.md`, then `docs/03-gap-and-positioning.md`.
> Full research: `docs/` (landscape, pain points, network ladder, architecture,
> protocol, platform constraints, stack decision, SFTTV + torrent analyses,
> performance, roadmap, risks, sources).

## Status

- [x] Research complete → `docs/`
- [x] **P0 spike (loopback-verified 2026-12-11):** Rust CLI transfer +
      resume works — 512 MB file killed mid-transfer, resumed with
      25/128 chunks skipped, BLAKE3 hash identical both ends.
- [ ] **P0 gate (real LAN):** ≥85% of `iperf3`, 20 GB file, two machines
  - Provisional (2026-12-11, single machine, loopback): 10 GB two-process
    transfer interrupted mid-flight (~2.4 GB sent, server restart), resume
    skipped 622/2560 chunks, final BLAKE3 identical both ends. Sender-reported
    40.2 MB/s including whole-file hash pre-pass — same-disk loopback, **not**
    an `iperf3` ratio. Real-LAN gate still pending a second device.
- [ ] P1 — Android + Android TV (Compose + `androidx.tv`)
  - Phone→CLI 10 GiB gate PASS 2026-12-13 (Wi-Fi, 24m47s ≈7.2 MB/s, SHA-256 identical both sides; resume-at-10GiB unproven). TV 5 GB gate remains (no TV/emulator).
  - Started (2026-12-11): UniFFI 0.33 surface in `core/transfer-ffi`
    (`send_files` / `serve` / `hash_file` / `engine_version`, blocking
    coarse-grained calls), Kotlin bindings generated into
    `apps/android/.../dev/easytransfer/ffi/`, and `arm64-v8a`
    `libuniffi_transfer_ffi.so` builds via `cargo-ndk` (verified ELF64/AArch64,
    symbols exported). Android Gradle scaffold + minimal UI next.
  - Minimal phone slice works (2026-12-11): APK installed via wireless ADB,
    native engine loads on device (`engineVersion=0.1.0`); phone→PC CLI
    16 MB and PC CLI→phone 3 MB over Wi-Fi, BLAKE3 identical both directions.
    Receive currently lands in app files dir (SAF save folder, foreground
    service, discovery, TV layout still to come).
  - Engine now hosted in `TransferService` (`dataSync` foreground service +
    wake/Wi-Fi locks; `serve_once` engine API added so the service loops
    per completed transfer): PC→phone receive verified with screen off /
    dozing (2026-12-11, hash match).
  - SAF receive folder done (2026-12-11): user picks a folder (persisted
    grant; Android 17 requires a subfolder, e.g. `Download/EasyTransfer`),
    the service copies each completed receive there — visible in Files —
    and deletes the internal staging copy (verified end-to-end, hash match).
  - Progress snapshots + cooperative cancel done (2026-12-11): engine
    progress callback + cancel token threaded through send/receive, UniFFI
    `TransferHandle` polling drives service notification/UI % and the
    Cancel button. Verified on device: 1 GB PC→phone receive cancelled
    mid-flight (partial + bitmap kept, no final file), resumed skipping
    9 chunks, final BLAKE3 identical.
  - Discovery done (2026-12-11): multicast announce+listen loop in the
    engine (CLI `serve` announces; Android service holds a MulticastLock
    and polls peers into the UI picker). Phone lists the PC by hostname
    and the PC logs the discovered phone — no typed IPs needed. Progress
    bar replaces %-log spam.
  - Receive confirmation done (2026-12-11): engine prepare-callback gates
    every incoming transfer before any partial is created (in-band reject,
    2-minute auto-reject timeout); Android shows an AlertDialog +
    notification Accept/Reject actions, with persisted trusted-device
    fingerprints for auto-accept. Verified on device: reject (clean error,
    no partial), accept+trust (fingerprint persisted), then auto-accept
    with no prompt.
  - Share-sheet send done (2026-12-11): `ACTION_SEND` target copies the
    shared file to cache, shows its BLAKE3, and queues a service send
    (verified end-to-end via ADB intent + FileProvider, hash match).
  - QR pairing done (2026-12-11, parallel agents): engine
    `QrPayload`/`parse_qr_payload`/`local_ipv4` (+unit tests), CLI `serve`
    prints a terminal QR + `qr-payload:` JSON (auto-detected LAN IP,
    `--ip` override); phone **Scan QR** (Google Code Scanner, no camera
    permission) validates the payload into the peer field. Scanned
    fingerprints are not auto-trusted.
  - Android TV skeleton done (2026-12-11, parallel agent): separate
    landscape `TvActivity` (plain Compose — no androidx.tv dependency),
    auto-serve, big QR (zxing) + address caption, D-pad prompt card
    (Accept pre-focused, Back = reject), progress + Cancel. Verified
    phone-as-TV: QR screen renders, 256 MB PC→phone receive hash-identical
    into the SAF folder. Real-TV/emulator 5 GB gate still pending hardware.
  - Discovery ladder complete (2026-12-11, parallel agents + integration
    fixes): mDNS register/browse (`_easytransfer._tcp`) and UDP subnet
    sweep (probe→unicast announce reply) in the engine; CLI `serve`
    registers/browses mDNS, `send --sweep` finds a receiver with no `--to`;
    Android discovery merges multicast+mDNS+sweep into one deduped peer
    list (self/IPv6 filtered). Verified: PC logs phone via sweep+mDNS,
    phone lists PC once by name, sweep-only send to phone hash-identical.
  - Docs sync complete (2026-12-11, audit + parallel agents): all 16
    `docs/` files now carry dated implementation-status notes reconciling
    the research/design with shipped P0+P1 reality (own-mode plain TCP, no
    LocalSend interop/TLS yet, unauthenticated fingerprints, per-chunk
    bitmap cost, plain-Compose TV, measured ~40 MB/s loopback / ~20 MB/s
    Wi-Fi, real-LAN + real-TV gates still open).
  - P2 first slice complete (2026-12-11, parallel agents + MSVC): minimal
    MSVC Build Tools installed (VS 18 BuildTools, VC x64 tools + Windows
    11 SDK 26100 + UCRT SDK) and rustup `stable-x86_64-pc-windows-msvc`
    toolchain dir-override set in `apps/desktop`. Tauri 2 + React GUI:
    manual-peer send (file picker, progress/cancel), receive with
    discovery announce + prepare prompt (trust/auto-accept, 120 s
    timeout), BLAKE3 hash, QR payload display. Verified on device both
    directions hash-identical, prompt accept/trust/auto-accept/reject
    exercised — incl. fixing a prepare-bridge deadlock (std mpsc
    instead of tokio-oneshot forwarder task).
  - P2 remainder complete (2026-12-11, parallel agents): GUI discovery
    (multicast + mDNS register/browse + one-shot sweep, deduped peer
    picker with click-to-fill), tray icon with close-to-tray and
    Quit/Show menu, full `tauri build` bundles — NSIS setup (2.63 MB)
    + MSI (3.97 MB), silent install→launch→uninstall verified.
    Discovery→send to phone hash-identical; tray cycle verified
    (close hides, click restores, Quit exits). P2 phase done except
    polish (code signing, Explorer shell integration).
  - P3 WAN design spike complete (2026-12-11, 3 parallel agents):
    decisions in `docs/14-p3-wan-design.md` — engine-owned Ed25519
    identity + cert-pinned mTLS (LAN first, kills spoofable trust),
    axum WebSocket signaling, SPAKE2 QR pairing + E2E AEAD tunnel
    relay v1 (passes the 5G gate without ICE heroics), direct P2P
    (QUIC vs WebRTC) decided by measured spike data, browser WebRTC
    in P4. Est. 4-6 weeks solo to gate.
  - P3 Phase 0 complete (2026-12-12, 4 parallel agents): engine
    identity (Ed25519 + rcgen cert, DPAPI-wrapped seed on Windows,
    app-private file on Android), LAN mTLS with cert pinning (ring
    provider; arm64 .so verified on device), transport-trait refactor,
    deterministic transferId + bitmap binding, engine TrustStore;
    old spoofable trust invalidated on all shells. Device-verified:
    wrong-pin rejected, correct-pin + trust/auto-accept, GUI<->phone
    TLS both directions hash-identical, phone prompt shows the
    authenticated fingerprint.
  - P3 Phase 1 complete (2026-12-12, 3 parallel agents): axum
    signaling server (WS challenge/register/presence/rooms, rate
    limits, /v1/info; 11 tests), engine SPAKE2 pairing (pinned
    spake2 0.4.0, confirmation tags) + ChaCha20-Poly1305 tunnel
    carrying the Phase-0 mTLS stream, CLI serve/send --signaling.
    Verified: 2 GB hash-identical over tunnel, wrong-secret rejected
    (pake confirmation failed), kill->resume with 255 chunks skipped
    at 39 MB/s loopback release. Integration fixes: server relay
    token bucket split from control plane, 32 KiB tunnel frames,
    room-peer-left tunnel-close handling, peer_device_id in
    room-peer-joined.
  - P3 Phase 2 code complete (2026-12-12, 4 parallel agents): engine
    typed pairing (EFF wordlists 7776/1296 embedded, digits+phrase,
    PAKE password = phrase), FFI WAN surface (serve/send WAN handles,
    room/typed generators, bindings regen), GUI WAN card (signaling
    URL, QR v2, typed generate/receive, send-over-WAN), Android WAN
    (second serve loop in FGS sharing staging->SAF pipeline, typed/QR
    pairing UI, share-queue send). Official 5G gate ATTEMPTED TWICE:
    phone on mobile data (Wi-Fi off) reached the GUI via Cloudflare
    quick tunnel — register/SPAKE2/tunnel/mTLS/manifest/trusted
    auto-accept all worked both times — but bulk throughput failed:
    attempt #1 ~0.2 MB/s aborted at ~5% (PC disk also filled mid-test);
    attempt #2 with rebuilt APK (240 KiB frames, frames 32->240 KiB,
    server cap 1 MiB) collapsed to ~0.03 MB/s on the phone leg
    (6/512 chunks in ~5 min, then 2 in ~4 min) and was aborted.
    Quick tunnel byte-throttles ~1 MB/s (confirmed PC-side: plain HTTP
    64 MB/65 s, WS relay 64 MB/157-204 s); phone-doze ruled out
    (wake lock held for whole send). Decision 2026-12-12: proceed on
    gathered evidence (internet path proven; bulk 2 GB completion
    already proven locally at 39 MB/s); 2 GB-over-mobile completion
    deferred to Phase 4 hosting, non-blocking (wording superseded
    2026-12-13: free-only hosting decision, no paid VPS — see the
    Phase 3 bullet below).
    Next: P3 Phase 3 — spike synthesized 2026-12-12 (`docs/15`, 3
    agents): spike-first iroh behind the stream trait (inner mTLS for
    the spike, same Ed25519 seed), gated on Android tls-ring build +
    PC<->PC prototype + phone-mobile >=10-trial path/CPU logging
    (PC has global IPv6; phone mobile IPv6 probe first). Spike gates
    1-2 PASSED 2026-12-12 (`experiments/iroh-spike`): PC<->PC 512 MB
    @ 87 MB/s hash-identical, direct path selected 0.2 s after relay
    start; Android arm64 tls-ring build clean, aws-lc absent (stripped
    spike binary 10.1 MB incl. tokio vs current .so 5.2 MB). Raw quinn =
    ceiling benchmark only; WebRTC+TURN = preserved fallback and
    P4-forced for browser. Engine integration spike DONE 2026-12-12:
    `direct-iroh` feature (seed bridge, pubkey-verified signaling
    lookup, inner mTLS overlay, tunnel fallthrough), CLI `--direct`
    verified PC<->PC incl. fallthrough (37 core tests, hash-identical).
    FFI/Android done 2026-12-12 (`startSendDirect`/
    `startServeDirectOnceGated`; JNI fallback resolver verified on
    device): LAN gate-3 trials PASS both directions hash-identical
    (2 GiB phone->PC + kill/resume, 512 MiB PC->phone; receiver-close
    race found and fixed).
  - P3 Phase 3 M2 PASSED (2026-12-13): phone receiver-first on mobile
    data (Wi-Fi off), PC dialed the offered carrier-IPv4 candidate and
    ran direct TLS+mTLS. The first run moved 172 MiB (43/50 chunks)
    before the carrier path went silent; the sender now has a 120 s
    stalled-path guard, and the second run resumed the missing chunks
    in a fresh session (28 MiB in 20.4 s, ~1.4 MB/s). The 200 MB SAF
    copy matched SHA-256 `0a271bb6...`. Step tracing: sender stderr
    with millisecond offsets, receiver steps in logcat tag
    `EasyTransfer`. Gate 5 PC legs pass (direct IPv6 18.1 MB/s,
    relay-only 18.4 MB/s, tunnel 81.0 MB/s, all hash-identical;
    formal firewall UDP-deny leg still open).
    The 512 MB longevity attempt established the direct carrier path
    but stalled at 19% after ~14 min on a degraded mobile path; the
    120 s stall guard and bitmap resume worked as designed, with the
    remaining chunks preserved. The >=5 min longevity leg then passed
    over Wi-Fi (4 GiB direct, 361.23 s, 11.9 MB/s, hash-identical).
    Mobile testing CLOSED by user decision 2026-12-13: the 512 MB
    attempt is incomplete (~100 MiB, 25/128 chunks, ~14 min at
    ~0.12 MB/s on weak 4G, then the carrier path died; stall guard
    fired cleanly, bitmap preserved in `big512.et-partial`/
    `big512.et-bitmap` stem sidecars) and its remaining ~412 MB must
    NOT be resumed on mobile (limited mobile data). Gate 4's literal
    ≥8/10 count (achieved: 2 completed mobile direct transfers + 1
    incomplete longevity attempt) and the 2 GB-over-mobile gate are
    WAIVED; all further transfer testing uses Wi-Fi only. JNI-context
    hardening DONE 2026-12-13 (Android-only `jni` 0.22.4 + Kotlin
    `NativeBridge` global ref; on-device proof + Wi-Fi smoke PASS).
    GUI direct-mode wiring DONE 2026-12-13 (`start_direct_receive`/
    `start_direct_send` Tauri commands + Direct (P2P) card,
    `direct-iroh` enabled for desktop; on-device GUI↔phone Wi-Fi
    smoke PASS via CDP-driven embedded build, phone SAF hash
    identical). Also landed: sender-side relay-size warning
    (>100 MiB tunnel sends) and Explorer "Send with EasyTransfer"
    verb (registry + argv→prefill wired and CDP-verified;
    single-instance named-pipe forwarding wired and CDP-verified).
    Remaining: Phase 4 free-tier/self-host hosting decision PARKED
    by user decision 2026-12-13 (decide later; free-only — no paid
    services/cards; BYO guide shipped, Vercel web config-ready).
    Gate 5 formal firewall leg PASS 2026-12-13 (see docs/15).
    Fresh local release artifacts built 2026-12-13 (NSIS/MSI/APK/CLI/
    signaling) — inventory + SHAs in docs/18; GitHub upload pending
    gh install/auth (user-side). In-app Connection-methods guidance
    (hotspot direct / same Wi-Fi / anywhere) shipped in GUI + Android;
    live hotspot-path transfer pending user toggle. One-click hotspot
    shipped 2026-12-13 (docs/19): GUI toggles Windows Mobile Hotspot
    via WinRT (spike-proven) with scan-to-join QR; Android joins via
    WifiNetworkSpecifier + auto-discovery; auto-off after transfer
    live-verified 2026-12-13 (docs/19).
- [x] P2 - Windows GUI (Tauri)
- [x] UX redesign 2026-12-13 (docs/20): competitor + psychology
      review done; Inc 1 desktop + Inc 2 Android — simple Home →
      Send / Receive staging, device cards, plain-words prompts/
      errors; Inc 3+4 sample-kit look (user-picked references):
      same cards/fields/pills in Light and Dark, System/Light/Dark
      picker remembered per device, % ring + details progress.
      Full console kept under Advanced tools. Both apps
      screenshot-checked in both modes; live simple-flow
      phone→GUI transfer SHA-256 identical; installed builds
      updated on PC + phone. Premium pass same day: press-only
      flows (apps look for devices and get ready on their own,
      files land in Downloads\EasyTransfer, recent devices,
      code-only Far-away sending, one-button retry), a shared
      line-icon set (no emoji), and smooth motion — staggered
      entrances, radar pulse, counting % ring, glass hero +
      floating menu; live transfers both ways with no typing,
      hashes identical. Later same evening, after the owner's cold-open
      test failed ("I myself won't be able to use it"), Simple was
      collapsed to ONE screen on both apps: a Send card (tap the device,
      pick a file, it sends — no separate Send page or "Send now") and a
      Receive card under it (ready shown at a glance), with the floating
      menu, hero and duplicate lists removed; live transfers both ways
      with the new flow, hashes identical. The owner's own cold test is
      still the real acceptance check. A visual redesign pass then
      matched the owner's sample kit instead of grey defaults (warm
      orange-tinted Light cards, vivid gradient Dark cards, field-style
      device rows, colored icon tiles) — its screenshots await the
      owner's approval before the next release is published. On
      2026-12-14 all three candidate designs became previewable on
      the phone via a temporary "Design preview" switcher (A Orange,
      B Bento, C Minimal). The owner rejected all three, then
      directed a rebuild around the flow of their most-used app
      (Yablio "Send Files to TV": two-button home → in-app file list
      → tap device to send → waiting receiver) on the phone first,
      in a Nothing OS monochrome/dot-matrix look filling the whole
      screen with dot animations. That Android rebuild shipped
      (desktop untouched until the owner approves the phone look;
      A/B/C switcher removed, docs/20).
- [ ] P3 — WAN (signaling + iroh direct primary / signaling-tunnel fallback, SPAKE2 pairing) — Gates 1–3 + Gate 5 PC legs pass, Gate 4 closed by user decision 2026-12-13 (2 mobile completions + 1 incomplete, count waived), Wi-Fi 4 GiB longevity PASS (361.23 s); Gate 5 formal firewall leg PASS 2026-12-13 (offer-fallback fix + rerun); Phase 4 free hosting PARKED (BYO shipped, Vercel web config-ready)
- [ ] P4 — Browser receiver + 1→N swarm mode — spikes 0–3 PASS 2026-12-13: JS interop + no-mTLS E2E + real-Rust resume + `web/receiver/` UI with FS-Access sink (`docs/16`); prepare prompt + bounded inflow + QR display PASS 2026-12-13; native-picker live test next (Blob mode live PASS 2026-12-13, hash-identical); swarm spikes PASS incl. signaling-mediated multi-peer rooms (production sender mode pending); Vercel static hosting config-ready (`vercel.json`), signaling stays BYO `wss://`
- [ ] P5 — iOS (Compose Multiplatform) — DEFERRED by user 2026-12-13 (no macOS/Xcode host; with macOS/Linux Tauri targets)

## Prerequisites (P0)

- Rust toolchain: https://rustup.rs (`winget install Rustlang.Rustup` on Windows)
- For the benchmark gate: `iperf3` on both machines

## P0 CLI (headless engine — no UI needed)

```powershell
# receiver (Windows, for example):
cargo run -p transfer-cli -- serve --dir D:\incoming --port 53317

# sender:
cargo run -p transfer-cli -- send .\movie.mkv --to 192.168.1.42:53317
```

Resume proof: start a large transfer, `kill` the receiver mid-transfer
(e.g. Ctrl-C / `Stop-Process`), restart `serve`, re-run `send` — only
missing chunks are re-sent; final file hash must match.

Verify speed against `iperf3 -c <receiver-ip>` from the sender.

## Layout

```
core/transfer-core   engine library (protocol, store, discovery, transfer)
core/transfer-cli    headless binary (P0 test vehicle + conformance reference)
core/transfer-ffi    UniFFI surface → Kotlin (P1)
apps/android         Kotlin + Jetpack Compose + androidx.tv (P1)
apps/desktop         Tauri 2 + React + TypeScript (P2)
server/signaling     WAN pairing only — never touches file bytes (P3)
web/receiver         Browser receiver (P4)
docs/                all research + protocol spec (docs/protocol.md)
```

## Free services ($0/month target)

Cloudflare STUN (unlimited) · Cloudflare Realtime TURN (1,000 GB egress/mo
free) · Cloudflare Worker + Durable Objects signaling (free tier) ·
GitHub Releases distribution. Details: `docs/04-network-paths.md`.

Status (2026-12-13): the list above is the original research target.
Current shipped path is iroh direct (free public N0 relays) with the
signaling tunnel as fallback; Cloudflare TURN is not in the shipped
path (free-only constraint — reportedly requires a billing card), and
the BYO self-host guide has landed (`docs/17-self-hosting.md` +
`server/signaling/README.md`); a shipped public default endpoint
remains parked by user decision 2026-12-13 (free-tier hosting
choice deferred, `docs/14`/`docs/15`).

## Differentiators vs incumbents

| | EasyTransfer | LocalSend | SFTTV |
|---|---|---|---|
| Resume after drop | ✅ chunk bitmap | ❌ open issues | ❌ |
| Android TV (remote + QR) | ✅ first-class | ❌ broken (8+ bugs) | partial, flaky |
| WAN (no same Wi-Fi) | ✅ P2P + TURN | ❌ in progress | ❌ LAN only |
| Folders | ✅ native tree | ✅ | ❌ files only |
| Ads/accounts | none | none | ads + IAP |
