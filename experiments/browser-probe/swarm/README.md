# EasyTransfer 1→N swarm spike — prototype only

Bounded spike proving the **chunk-exchange logic** of swarm mode
(`docs/06-transfer-protocol.md`: "1→N: receivers exchange bitmaps and fetch
missing chunks peer-to-peer (torrent-style rarest-first). One upload seeds N
receivers. Reuses the chunk/bitmap layer; no BitTorrent wire protocol") over
loopback TCP in a single Node process. It is **not** a production transport
decision and adds no production code.

## What it proves

- One source uploads a 10 MiB file, sending **each chunk byte exactly once**
  across all receivers: even-indexed chunks → Receiver A, odd → Receiver B
  (`sourceBytesSent == fileSize`).
- Receivers verify a **per-chunk hash before marking the bitmap bit** and
  before writing the chunk at its file offset.
- A and B then open a **direct A↔B loopback TCP connection**, exchange
  bitmaps, and fetch missing chunks **in both directions** on that one
  connection (B fetches evens from A; A fetches odds from B).
- Both receivers then **whole-file SHA-256 verify** against the source.
- Failure drill: serving peer A corrupts chunk 0's payload by one byte on
  B's first fetch attempt. B's per-chunk verify fails, B does **not** mark
  the bit, retries, and completes (see `failedPeerChunkAttempts=1`).

## What it does NOT prove

- No signaling-room integration and no multi-peer room relay changes.
- No NAT traversal, WebRTC, or any receiver-to-receiver transport choice —
  A↔B here is direct loopback TCP in one process. (Signaling-room relay vs
  direct connections remains deliberately undecided.)
- No rarest-first scheduling across >2 peers (only 2 receivers, fixed
  even/odd seeding; no peer churn, tit-for-tat, or endgame mode).
- Chunk size differs: **1 MiB here vs 4 MiB in production** (chunking is
  local to this spike harness).
- No identity/auth between receivers, no resume across restarts, no
  `.et-partial` staging semantics (plain preallocated `out/receiver-*.bin`
  files), no peer disconnect/rejoin handling beyond the one corruption retry.

## How to run

Requires Node ≥ 18 (developed/verified on Node v22.23.2). No build step, no
new npm dependencies: per-chunk hashing reuses BLAKE3 from
`../ts/node_modules/@noble/hashes/blake3.js` if present, else falls back to
SHA-256 via `node:crypto` (the script prints which it used).

```powershell
cd experiments/browser-probe/swarm
node swarm.mjs
```

- Source file: prefers
  `%LocalAppData%\Temp\opencode\et-direct-phone\spike10.bin`
  (10485760 B, SHA-256 `e5b844cc…`). If absent, a deterministic
  pseudo-random 10 MiB file is generated there (mulberry32; an explicit path
  may override via `node swarm.mjs <path>`).
- Outputs (plain files, overwritten per run): `out/receiver-a.bin`,
  `out/receiver-b.bin`.
- Framing (spike-local): `[u32BE bodyLen][u8 type][payload]`; types
  META / CHUNK / BITMAP / REQUEST / DONE over ephemeral loopback ports.
  Peer-served chunks are read back from the receiver's own output file.

## Captured PASS output (canonical run, existing spike10.bin)

```
EasyTransfer 1->N swarm spike (prototype-only, loopback TCP, single Node process)
chunkSize=1048576 (1 MiB, spike-local; production EasyTransfer uses 4 MiB chunks)
perChunkHash=BLAKE3 (@noble/hashes via ../ts/node_modules)
source=spike10.bin size=10485760 generated=false sha256=e5b844cc57f57094ea4585e235f36c78c1cd222262bb89d53c94dcb4d6b3e55d
sourceChunks=10
[seed] source->A chunks=0,2,4,6,8 bytes=5242880
[seed] source->B chunks=1,3,5,7,9 bytes=5242880
bitmapA_after_seed=1010101010
bitmapB_after_seed=0101010101
[peer] A<->B bitmap exchange: A=1010101010 B=0101010101
[peer] B requests chunk 0 from A (attempt 1)
[peer-drill] B fetch chunk 0 attempt 1: BLAKE3 mismatch (simulated corruption) — not marking bitmap, retrying
[peer] B requests chunk 0 from A (attempt 2)
[peer] B requests chunk 2 from A (attempt 1)
[peer] B requests chunk 4 from A (attempt 1)
[peer] B requests chunk 6 from A (attempt 1)
[peer] B requests chunk 8 from A (attempt 1)
bitmapB_after_peer_fetch_from_A=1111111111
[peer] A fetched odds from B over the same A<->B connection
bitmapA_final=1111111111
bitmapB_final=1111111111
sha256Source=e5b844cc57f57094ea4585e235f36c78c1cd222262bb89d53c94dcb4d6b3e55d
sha256A=e5b844cc57f57094ea4585e235f36c78c1cd222262bb89d53c94dcb4d6b3e55d
sha256B=e5b844cc57f57094ea4585e235f36c78c1cd222262bb89d53c94dcb4d6b3e55d
sourceBytesSent=10485760
peerBytesFetchedByA=5242880
peerBytesFetchedByB=5242880
peerFetchAttemptsByB=6
peerWireBytesByB_includingFailedAttempt=6291456
failedPeerChunkAttempts=1
sourceSentEachChunkExactlyOnce=true
finalSha256A_matches_source=true
finalSha256B_matches_source=true
wallTimeMs=272
RESULT: PASS
```

(`wallTimeMs` varies per run; everything else is deterministic. The
generate-if-absent branch was also exercised once under a fake `USERPROFILE`:
generated source SHA-256 `c986aff169a8153b2c1661d6687ba00c0d8cbc1f85976b6738e75f3d4e7fbeba`,
same PASS shape, then canonical outputs were restored by re-running against
the preferred spike10.bin.)

Independent check performed outside the script: PowerShell
`Get-FileHash -Algorithm SHA256` on source and both outputs all give
`E5B844CC57F57094EA4585E235F36C78C1CD222262BB89D53C94DCB4D6B3E55D`
(10485760 B each), and a byte-by-byte compare against the source is equal
for both receivers.

Instrumentation semantics: `peerBytesFetchedByA/B` count **verified,
accepted** chunk payload bytes only. B's corrupted first attempt for chunk 0
(1048576 payload bytes on the wire) is counted separately in
`peerWireBytesByB_includingFailedAttempt` (= 6291456) and
`peerFetchAttemptsByB` (= 6).

## Open production-integration questions (not answered by this spike)

- Transport between receivers: direct WebRTC data channels vs relaying
  through the signaling room vs LAN TCP — who can reach whom behind NATs,
  and what happens when direct peer paths fail?
- Signaling-room changes for multi-peer: room membership/roles, bitmap
  dissemination (full mesh vs room-broadcast vs source-mediated), and
  ordering of seed assignment vs peer fetch.
- Identity/auth between receivers: how peers prove they belong to the same
  transfer (pairing secrets, per-receiver keys), and how the source's chunk
  manifest (hashes) is distributed/trusted so a peer cannot poison chunks.
- Rarest-first scheduling at >2 peers: bitmap gossip frequency, request
  pipelining/cancellation, endgame duplication, and peer churn (join/leave
  mid-transfer, source disconnects early).
