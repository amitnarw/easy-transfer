# EasyTransfer protocol — living spec

Status: v0 (own protocol) + LocalSend v2.2 compatibility layer.
Normative text lives here; code: `core/transfer-core`.

**Implementation status (2026-12-12):** own-mode v1 runs over **TLS 1.3
(mutual, cert-pinned; length-prefixed JSON framing inside, see
`transfer.rs`/`crypto.rs`)** — Phase 0 landed 2026-12-12 (identity +
pinning + trust migration). The §2 base-URL text was the design target
for this; WAN (§4) still unbuilt. Discovery
(multicast, mDNS, UDP-probe sweep) and QR pairing are implemented (§1
notes). LocalSend v2 compat (§3) and WAN (§4) are **not** implemented
yet; signaling server is a health-check placeholder.
WAN design (spike synthesis, decisions, phased plan):
`docs/14-p3-wan-design.md` — that doc supersedes §4 as the current plan. Where implemented
behavior differs from the target text below, dated implementation notes
call it out.

## 1. Ports & discovery

- TCP (transfer): `53317` (own mode + LocalSend-compat mode share the port;
  content-negotiated by path `/api/easytransfer/v1/*` vs `/api/localsend/v2/*`).
- UDP multicast discovery: `224.0.0.167:53317` (pinned to 224.0.0.0/24 —
  some Android NICs reject other groups; same constraint as LocalSend).
- mDNS/DNS-SD (own mode): `_easytransfer._tcp` on port 53317.
- Subnet sweep fallback: `POST /register` to each /24 host (200 ms timeout,
  bounded parallelism).
- QR payload (JSON): `{v:1, name, ip, port, fp: "<sha256-cert-fingerprint>", did: "<device-id>"}`.

Implementation notes (2026-12-11):
- Multicast announce **and listen** implemented (`discovery::discovery_loop`:
  announce every 2 s, join group, first-sighting peer callback, self-fingerprint
  filtered). Android holds a `MulticastLock` while discovering.
- mDNS implemented via `mdns-sd`: register + browse `_easytransfer._tcp.local.`
  with TXT `fp`/`alias`/`device_type`. Browse results are IPv4-only
  (non-loopback preferred); the transport is IPv4 `ip:port` today.
- Subnet sweep implemented as **UDP probe**, not `POST /register`: a
  `probe:true` Announce (fingerprint `"sweep"`) is unicast to every `/24`
  host at UDP 53317; `discovery_loop` peers reply with their announce
  unicast to the source. There is no HTTP register endpoint yet.
- QR pairing implemented both display directions: CLI `serve` prints the
  payload JSON + terminal QR (LAN IP auto-detected, `--ip` override); the
  Android TV activity renders it as a bitmap; the phone scans via Google
  Code Scanner (no camera permission) and validates `v`/`ip`/`port` into
  its peer field. Scanned fingerprints are **not** auto-trusted.
- `fp` today is **not** a cert fingerprint: CLI uses `BLAKE3(alias:port)`,
  Android a persisted random device UUID. It becomes a TLS cert
  fingerprint when §2 transport lands; until then treat it as a
  self-filter/display identity only, never as authentication.

## 2. Own protocol v1

Base: `https://<peer>:53317/api/easytransfer/v1` (TLS 1.3, self-signed
per-device cert; fingerprint = SHA-256 of cert).

### 2.1 Register / discovery

`POST /register` — body: `{alias, version, deviceModel, deviceType,
fingerprint, port, protocol:"https", features:["resume","v2compat","swarm"]}`.
Response mirrors sender + `features`. Multicast announce uses same shape.

### 2.2 Prepare (manifest + bitmap exchange)

`POST /prepare-upload`:
```json
{ "info": {…device…}, "transferId": "uuid", "chunkSize": 4194304,
  "senderAlias": "DESKTOP-XYZ", "senderFingerprint": "…",
  "files": { "<fileId>": { "fileName": "DCIM/VID_001.mp4", "size": 8589934592,
    "fileType": "video/mp4", "blake3": "…", "mtime": "2026-…Z" } } }
```
Response:
```json
{ "sessionId": "…", "files": { "<fileId>": { "token": "…",
  "bitmap": "<base64 chunk bitmap; bit=1 means receiver HAS chunk>" } } }
```
Errors: 204 nothing needed · 400 bad body · 401 PIN · 403 rejected ·
409 session busy · 429 rate-limited · 500.

Implementation notes (2026-12-11):
- `senderAlias`/`senderFingerprint` are implemented as optional manifest
  fields (`#[serde(default)]`, wire-compatible with older senders).
- **Receive confirmation gate:** before creating any partial, the receiver
  presents the manifest to its embedder callback. Android shows a prompt
  (sender alias/peer, fingerprint prefix, file list/sizes; 120 s timeout →
  reject; "trust this device" persists the fingerprint for auto-accept).
  Rejection is answered in-band with `accept:false` (sender sees
  "receiver rejected transfer") and **no** partial/bitmap is created.
  The CLI receiver auto-accepts (no callback).
- Bitmap is persisted after **every** chunk today (correctness first);
  the ~64 MB batched checkpoint below is the planned production behavior.
- Bitmap validity is currently trusted from the sidecar file; binding it
  to `transferId` + size + chunk hashes is planned (see code comments).

### 2.3 Chunk upload

`POST /upload?sessionId=…&fileId=…&chunk=<index>&token=…`
Body: raw chunk bytes (≤ chunkSize; last chunk may be short).
Response 200 `{}` or 422 checksum mismatch (receiver verifies per-chunk
hash sent in `X-Chunk-Hash` header; own mode: BLAKE3).
Parallel calls allowed (bounded streams).

Bitmap persisted by receiver after each accepted chunk (batched flush).

### 2.4 Cancel / finish

`POST /cancel?sessionId=…` — sender aborts; receiver keeps partial file +
bitmap for resume if `transferId` matches a later prepare.
`POST /finish?sessionId=…` — all chunks present; receiver verifies
whole-file hash → rename partial to final, restore mtime. 422 on mismatch.

### 2.5 Reverse (download API, browser/no-app receivers)

`POST /prepare-download` → manifest; `GET /download?sessionId&fileId&offset`
with `Range` support for browser resume. Plain HTTP allowed here only
(browsers reject self-signed certs) — same trade-off as LocalSend §5.

## 3. LocalSend v2.2 compatibility

Implemented verbatim from `localsend/protocol` v2.2:
`POST /api/localsend/v2/register`, `POST /prepare-upload`,
`POST /upload?sessionId&fileId&token` (whole-file body),
`POST /cancel`, `POST /prepare-download`, `GET /download`, `GET /info`.
`prepare-upload` file entries carry optional `sha256` (422 on mismatch).
Fingerprint semantics, error table (204/400/401/403/409/429/500), and
deviceType enum (`mobile|desktop|web|headless|server`) per spec §7.
Compat transfers are all-or-nothing (no Range/bitmap). Capability is
negotiated via `register`; own-mode peers advertise `features`.

## 4. WAN / pairing

6-char room code or QR (128-bit secret preferred) → signaling server
(Cloudflare Worker+DO or axum) exchanges SDP/ICE → WebRTC data channel or
QUIC. Session key via SPAKE2(code). TURN: Cloudflare Realtime
(`turn.cloudflare.com`, STUN `stun.cloudflare.com:3478`, free unlimited;
TURN free within 1,000 GB/mo egress). Endpoints configurable at runtime.

## 5. Security

TLS 1.3 (mTLS optional pinning after first pairing), Ed25519 device
identity, TOFU trust store, trusted-device auto-accept, per-chunk +
whole-file hashes, PAKE for short-code WAN sessions. No file bytes ever
transit signaling/relay servers in clear (relay sees ciphertext only).

## 6. Versioning

`version` field in register: own `1.x`, compat `2.x`. Unknown fields
ignored. Breaking changes bump major in path (`/v2/`).
