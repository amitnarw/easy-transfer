# 16 — P4 browser receiver spike (started 2026-12-13)

Status: **Spike 1 (crypto interop) PASS** — a from-scratch TypeScript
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

Engine-side changes this implies (Spike 2, not yet implemented):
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

1. **Spike 0 — signaling register from JS:** Ed25519 keypair
   (noble; WebCrypto Ed25519 is Chromium-newer-only), `device_id =
   b64url-nopad(SHA256(pubkey))`, sign `"{nonce}|{device_id}|{alias}|{ts}"`,
   challenge→register→create-room against a local server; confirm a
   native peer sees `room-peer-joined`. Ephemeral-per-load identity
   first; persistence (IndexedDB) decided later.
2. **Spike 2 — no-mTLS profile end-to-end (≤16 MB):** native sender
   browser-mode flag (above); browser completes
   register→room(A)→PAKE(A)→tunnel→manifest→prepare prompt→chunks,
   writing via File System Access (Chromium) with an honest Blob
   fallback for the spike. Includes **BLAKE3 JS probe** (chunk +
   whole-file verify must match Rust `blake3` crate).
3. **Spike 3 — streaming + resume:** directory handle chosen upfront
   (picker needs a user gesture), `<name>.et-partial` seek-writes,
   bitmap sidecar/IndexedDB keyed by the deterministic
   `transfer_id`, kill/reload → re-pair → resume, backpressure,
   JS-crypto throughput over the relay tunnel at 4 MiB chunks.
4. **Then `web/receiver/` UI:** pairing generation/display by the
   browser (typed digits+phrase primary; QR v2 needs a no-cert
   `pk`/`fp` story — `device_id` pin replaces the fingerprint pin),
   signaling URL input, prepare prompt, progress/cancel. The current
   placeholder's "enter the 6-character code" text is stale (shipped
   flow is 6 digits + word phrase, shown by the receiver).

Deployment note: an HTTPS-hosted page needs `wss://` signaling (the
axum binary is plain TCP, needs a terminator) — parked with the
Phase 4 hosting decision; local/LAN `ws://` works for spikes.
