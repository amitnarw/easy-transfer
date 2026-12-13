# 16 — P4 browser receiver spike (started 2026-12-13)

Status: **Spikes 0–3 PASS** (register, crypto, no-mTLS E2E,
streaming/resume + web UI) — a from-scratch TypeScript
SPAKE2 + AEAD-tunnel implementation (`experiments/browser-probe/ts/`)
completes PAKE + confirmation + tunnel framing byte-identically
against the real Rust engine `PakeState` (role A) in a live
two-process exchange. No product code changed yet. Next spikes:
signaling register probe, no-mTLS browser profile end-to-end on a
small file, then streaming/resume + UI.

## Why this order

A browser receiver cannot speak the inner mTLS layer every native
WAN path runs inside the tunnel (no TLS-terminating API in JS), so
the transport/profile decision had to be settled before UI work.
Crypto interop is the long pole that could invalidate the whole
tunnel approach; it is now proven. The chosen direction for the
spike build is **no-mTLS browser profile over the existing
signaling tunnel** (PAKE-authenticated tunnel plaintext straight
into the length-prefixed manifest framing), *not* WebRTC-first:
the tunnel already works with the shipped sender against any
PAKE+tunnel peer, needs no TURN (free-only constraint), and the
browser-as-receiver roles map cleanly (browser = host/receiver =
SPAKE2 role A + `create-room`; native sender = role B + `join-room`,
exactly today's `serve_wan_once`/`send_files_wan` pairing geometry).
WebRTC remains the documented fallback if relay-through-signaling
throughput from JS proves unacceptable.

Engine-side changes this implies (Spike 2, implemented 2026-12-13):
sender gains a browser-peer mode in `send_files_wan` (after PAKE
confirmation, skip the inner TLS client handshake and run
`send_over_stream` directly on the tunnel; peer identity =
PAKE/server-asserted `device_id` in place of the cert fingerprint
pin). The browser receiver implements the receive side of
`serve_stream` semantics itself (manifest → prepare prompt →
per-chunk BLAKE3 verify → bitmap → finish/ack), which also means
**BLAKE3 in JS** is still to be probed (Spike 1 covered SPAKE2 +
ChaCha20-Poly1305 only).

## Interop spec (condensed; code is authoritative)

Sources: `core/transfer-core/src/crypto/pake.rs`, `tunnel.rs`,
`signaling.rs`; `spake2 0.4.0` crate (`Ed25519Group`).

- Group: Edwards25519 (curve25519-dalek). Blind points M/N are the
  crate's fixed compressed generators (hex in `spake2/src/ed25519.rs`).
- Password scalar `w`: HKDF-SHA256(salt empty, IKM=password,
  info=`"SPAKE2 pw"`, 48 B) interpreted big-endian mod L.
- A: `X = x·G + w·M`, msg `0x41‖X`; B: `Y = y·G + w·N`, msg
  `0x42‖Y` (33 B; relayed with `0x01` classifier prefix).
- Shared `K = SHA256(SHA256(pw)‖SHA256(idA)‖SHA256(idB)‖X‖Y‖K_elem)`
  where `K_elem = x·(Y − w·N)` (A) / `y·(X − w·M)` (B), elements
  compressed. Identities are the two `device_id` strings.
- EasyTransfer layer: `th = SHA256(a_msg‖b_msg)` (full 33 B, A-then-B);
  confirm keys via HKDF-SHA256 (salt None, info
  `"easytransfer-wan-v1-confirm-a/b"‖th`); tags
  `HMAC(Kc, "confirm-a/b"‖th)`; tunnel material
  `Kb = HKDF(K, "easytransfer-wan-v1"‖th, 64)`, A send=`Kb[0..32]`,
  B reversed.
- Tunnel frame: `0x03 ‖ counter:u64be ‖ ChaCha20Poly1305(key,
  nonce=0x00000000‖counter:u64be, pt)` (tag appended, no AAD),
  counter from 0 strictly in order per direction, plaintext
  ≤245,760 B; close = `[0x04]`.
- TS side uses `@noble/curves` (ed25519 points), `@noble/hashes`
  (sha256/hkdf/hmac), `@noble/ciphers` (chacha20poly1305) — all
  v2.5.0, no `node:crypto`, so the probe code is browser-portable.

## Probe results (2026-12-13)

- TS implementation reproduces the `spake2` crate's own test vector
  (`b_msg`, shared `K`) exactly.
- Live exchange vs real Rust `PakeState` (fixed inputs:
  pw=`07×16`, ids `host-device-id`/`joiner-device-id`, TS B scalar
  fixed from 64×`0xCD` wide-reduced; plaintext pattern `i%251`,
  1000 B, counter 0 both directions):
  - `th` identical both sides
    (`200d62a50800df0c76b280a1b19d5f104365f2b589f83e8c153b2e8acc535f32`);
  - crossed keys equal (A send = B recv, A recv = B send) and
    confirmation tags cross-verify in both directions;
  - tunnel frames decrypt correctly **both** directions
    (Rust decrypts the TS frame; TS decrypts the Rust frame).
- Artifacts: `experiments/browser-probe/` (Rust role-A harness
  against the real engine `PakeState`; `ts/` TS role-B probe with
  README + run instructions). One recorded run = reusable golden
  fixture for future TS tests.

## Known gaps / next spikes

1. **Spike 0 — signaling register from JS: DONE (2026-12-13).**
   `experiments/browser-probe/ts/receiver.mjs` registers with a
   noble Ed25519 keypair (fixed spike seed env, default device_id
   `MJfi3uLLSjS1OEDNtwWu1xBnw29o2w4PVZw_P6BDMV8`; persistence in the
   browser build is still to decide), signs the canonical register
   string, creates the room and prints a flushed `READY` line before
   `room-peer-joined` so a launcher can start the native sender.
   Verified live against the local signaling server.
2. **Spike 2 — no-mTLS profile end-to-end: DONE (2026-12-13).**
   Native sender: `send_files_wan_browser` in transfer-core
   (PAKE role B, device_id pin checked before PAKE, then
   `send_over_stream` directly on tunnel plaintext; CLI
   `send --signaling … --browser [--expect-device ID]`, conflicts
   with `--direct`/`--expect-fp`). JS receiver completes
   register→room(A)→PAKE(A)→tunnel→manifest→auto-accept→chunks with
   per-chunk + whole-file **BLAKE3 verify in JS** (noble blake3,
   byte-compatible), store.rs-compatible `.et-partial`/`.et-bitmap`
   sidecars (persist-after-verify, resume-validated), Ack, cleanup.
   Live E2E (LAN signaling 127.0.0.1:18787): 10 MiB file, 3 chunks,
   sender "done … 14.7 MB/s wire", receiver Ack + exit 0, output
   SHA-256 `e5b844cc…` = source; wrong `--expect-device` pin is
   rejected before PAKE (exit 1, nothing received). Resume and
   multi-file manifests were additionally exercised against a fake
   JS sender (partial→resume-skip→complete; 2-file manifest).
   Backpressure note: receiver inflow is unbounded in-memory in the
   spike (Rust pump bounds at 64 frames) — carried into the web port.
3. **Spike 3 — streaming + resume + web UI: DONE (2026-12-13).**
   - Real-Rust interrupted resume (Node receiver): receiver killed
     after chunk 0 of 200 MB persisted (valid sidecar, sender
     `early eof`); restarted receiver + resent — sender reported
     `1 chunks skipped via resume`, final SHA-256 `0a271bb6…` =
     source, sidecars cleaned.
   - `web/receiver/` is now a real Vite app (vanilla JS modules,
     noble pinned): pairing generation by the browser (hex +
     typed digits/EFF-short phrase, wordlist order-identical to
     Rust), signaling URL (localStorage), destination picker,
     Start/Stop, prepare prompt (Accept/Decline before any file is
     written; decline replies `accept=false` so the sender errors
     `receiver rejected transfer`), pairing QR (native WAN QR v2
     payload mirrored `{v,name,room,secret,pk,fp,sig_url}`; `fp` is
     the SHA-256(pubkey) analogue — browsers have no cert), bounded
     inflow (64 decoded-relay-frame cap mirroring Rust; raw socket
     events parked unparsed beyond the cap; high-water logged),
     progress, log. Crypto port byte-identical to the proven spike
     (fixed-input cross-check; crypto.js untouched by polish).
   - FS-Access sink: directory handle from a button gesture,
     `<stem>.et-partial` truncate-to-size, seek-writes after
     BLAKE3 verify, sidecar persisted per chunk, streamed
     whole-file verify, move/copy finalize. Verified live in
     headless Chrome via CDP with the picker faked by an OPFS
     directory handle (same FileSystemDirectoryHandle surface):
     10 MiB file received from the Rust `--browser` sender at
     21.0 MB/s wire, OPFS read-back SHA-256 `e5b844cc…` = source,
     sidecars cleaned. The native picker dialog itself was NOT
     exercised live. The Blob/memory fallback WAS exercised live
     2026-12-13: Chrome headless on an insecure LAN origin (no File
     System Access API, no `crypto.subtle` — page unaffected, noble
     is pure JS), Rust `--browser` sender delivered 10 MiB at
     19.5 MB/s wire, browser-downloaded file SHA-256 `e5b844cc…` =
     source. Known Blob limitation: downloads use basename only, so
     nested manifest paths flatten (FS sink preserves directories).
   - Polish landed 2026-12-13 (main-agent re-verified): prepare
     prompt — CDP DECLINE case left OPFS empty, sender exit 1
     `receiver rejected transfer`; ACCEPT cases hash-identical
     (10 MiB `e5b844cc…`, 200 MiB `0a271bb6…` @ 21.4 MB/s wire).
     Bounded inflow: cap enforced by construction (raw events
     parked unparsed past 64 decoded frames; wire unchanged, no
     credit frames invented — honest limit: browser socket buffers
     remain underneath); observed high-water 5 frames in loopback
     runs, cap not driven to limit. QR: payload fields verified
     equal to DOM/identity (`pk`/`fp` recomputed independently) and
     OPTICALLY DECODED PASS 2026-12-13 (jsQR/pngjs outside the page;
     decoded text == `dataset.payload` exactly, both generations,
     main-agent re-run). Stop-during-prompt PASS 2026-12-13
     (main-agent re-run: prompt hides, Start re-enabled, OPFS
     empty, sender exits 1 `early eof` in ~0.5 s — note the Stop
     path closes the socket before the in-band `accept=false`
     write lands, unlike the Decline button's clean rejection).
   - Remaining P4 work: native-picker smoke by a human (1-min
     click-through, e.g. on the Vercel page) and the 1→N swarm
     production integration (spikes PASS 2026-12-13:
     `experiments/browser-probe/swarm/` logic + `swarm2/` over real
     signaling multi-peer rooms — server delta landed
     backward-compat with 13 tests, source sent each byte once,
     peers fetched missing chunks via relay, both hash-identical;
     Rust sender swarm mode, receiver auth, rarest-first remain,
     formal 1→3 gate needs TV hardware).

Deployment note: an HTTPS-hosted page needs `wss://` signaling (the
axum binary is plain TCP, needs a terminator). Static hosting is
config-ready for Vercel (`web/receiver/vercel.json`, root directory
`web/receiver`, optional `VITE_SIGNALING_URL` env seeding the
signaling field; user decision 2026-12-13) — dashboard import and a
public `wss://` signaling endpoint (BYO per `docs/17`, which now has
a Vercel section) remain user-side; local/LAN `ws://` works for spikes.
