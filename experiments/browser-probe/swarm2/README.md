# EasyTransfer swarm increment 1 — swarm2 prototype over real signaling

Bounded increment on top of the direct-TCP swarm spike (`../swarm/`):
backward-compatible **swarm rooms in the real signaling server**
(`create-room` with `"swarm": true` → up to 8 members; optional relay
`"to": "<device_id>"` unicast; relay without `to` broadcasts to all other
members) plus a prototype that runs the swarm chunk exchange **through
that signaling server** instead of loopback TCP.

**Prototype only.** One Node process acts as all three peers (Source,
ReceiverA, ReceiverB — labelled as such in the output; not three
processes/machines). Inner framing is prototype JSON inside relay `data`
(see below), with **no PAKE/tunnel auth**, no production sender, and no
rarest-first scheduling.

## What it proves

- The real signaling binary supports a 3-member swarm room end-to-end:
  register (Ed25519, framing copied from `../ts/receiver.mjs`), `create-room`
  with `"swarm": true`, two `join-room`s, existing members notified.
- Source seeds a 10 MiB file sending **each chunk byte exactly once**
  (`sourceBytesSent == fileSize`): evens unicast (`"to"`) to ReceiverA,
  odds unicast to ReceiverB, each 1 MiB chunk fragmented into 256 KiB
  `chunk-part` frames so outer signaling frames stay under the server's
  1 MiB frame cap.
- Meta (size/chunk hashes/SHA-256) and bitmaps are **broadcast** (relay
  without `to`) through the swarm room.
- Receivers verify the **per-chunk BLAKE3 before marking the bitmap bit /
  writing** (`acceptPart` in `swarm2.mjs`, same semantics as `../swarm/`),
  then fetch missing chunks from each other via unicast `fetch` requests
  and unicast `chunk-part` replies — all relayed by signaling, no direct
  A↔B socket.
- Both receivers whole-file SHA-256 verify against the source.

## What it does NOT prove

- **No PAKE/auth between receivers** (or source↔receiver) in this
  prototype: relayed inner JSON is unauthenticated plaintext. Room
  membership is only signaling registration; the meta/chunk-hash list is
  broadcast unauthenticated. A production sender must bound who may join
  a transfer's room and how the trusted manifest (chunk hashes) is
  distributed/authenticated so a peer cannot poison chunks or bitmaps.
- No production wire: prototype JSON-in-relay with double base64
  (inner `dataB64` fragment, then the whole inner JSON base64'd into
  relay `data`). Production should reuse the PAKE tunnel framing per
  peer pair (245760-byte plaintext frames already fit the 1 MiB cap).
- No production Rust sender swarm mode: the Rust sender still creates
  default 2-member rooms and serves one receiver per transfer (see the
  compat smoke below). How it would seed N receivers (bitmap-aware
  assignment, per-receiver tunnels, source early-leave, resume) is open.
- No rarest-first (>2 peers), pipelining, cancellation/endgame, peer
  churn mid-fetch, or resume across restarts. Fixed even/odd seeding;
  fetch lists are sent whole and sequentially.
- Chunk size 1 MiB here vs 4 MiB in production; plain preallocated
  `out/receiver-*.bin` staging (no `.et-partial`/bitmap sidecar).
- Performance: broadcast fan-out through the signaling relay multiplies
  server egress per sender frame (up to 7 deliveries); the per-connection
  relay token bucket counts sender frames, not fan-out deliveries.
  Throughput/abuse implications are undecided for production.

## How to run

Prereqs: Node ≥ 18 (verified on v22.23.2); noble imports reuse
`../ts/node_modules` (run `npm install` in `../ts` if absent) for Ed25519 /
SHA-256 identity and BLAKE3 — BLAKE3 falls back to SHA-256 via
`node:crypto` if `@noble/hashes/blake3.js` is unreachable (printed as
`perChunkHash=SHA-256 (node:crypto fallback)`).

**Step 0 — start signaling on 18788 with the swarm-capable build first**
(manual mode), or use `SIGNALING_BIN` (spawn mode):

```powershell
# Build (offline env per repo convention). NOTE: if the pre-existing
# 18787 instance is running server\signaling\target\release\easy-transfer-signaling.exe,
# Windows locks that .exe and cargo cannot overwrite it — build to an
# alternate CARGO_TARGET_DIR instead of touching the 18787 instance:
$env:CARGO_TARGET_DIR = 'C:\Users\Narwal\AppData\Local\Temp\opencode\et-swarm2-signaling-target'
cd server\signaling
cargo build --release -p easy-transfer-signaling

# Manual: run YOUR instance on 18788 (do not disturb any 18787 instance):
$env:PORT = '18788'
& "$env:CARGO_TARGET_DIR\release\easy-transfer-signaling.exe"
```

```powershell
cd experiments\browser-probe\swarm2

# Manual mode (server already on 18788):
node swarm2.mjs            # ws://127.0.0.1:18788/v1/ws by default
#   env overrides: SIGNALING_URL=ws://127.0.0.1:18788/v1/ws
#                  SWARM2_PORT=18788
#   optional argv[2]: explicit source file path

# Spawn mode (script spawns SIGNALING_BIN on SWARM2_PORT and kills its
# child at exit):
$env:SIGNALING_BIN = 'C:\Users\Narwal\AppData\Local\Temp\opencode\et-swarm2-signaling-target\release\easy-transfer-signaling.exe'
$env:SWARM2_PORT = '18789'   # optional; default 18788
node swarm2.mjs
```

- Source file: prefers `%LocalAppData%\Temp\opencode\et-direct-phone\spike10.bin`
  (10485760 B, SHA-256 `e5b844cc57f57094ea4585e235f36c78c1cd222262bb89d53c94dcb4d6b3e55d`).
  If absent, a deterministic pseudo-random 10 MiB file is generated there
  (mulberry32, as in `../swarm/`).
- Outputs (overwritten per run): `out/receiver-a.bin`, `out/receiver-b.bin`.
- Identities are SPIKE ONLY: Ed25519 seeds are 32 bytes of `0x11`/`0x22`/`0x33`
  (Source/A/B). Room id is 16 random bytes hex per run.
- Server unit tests (`cargo test -p easy-transfer-signaling`): 13 passed,
  including `swarm_room_unicast_broadcast_unknown_target_and_survivor` and
  `swarm_room_full_at_eight` (default-room tests unchanged).

## Captured PASS output (manual mode on 18788, existing spike10.bin)

```
EasyTransfer swarm2 prototype over REAL signaling (single Node process acting as Source + ReceiverA + ReceiverB)
PROTOTYPE framing inside relay data only — NOT production wire; no PAKE/tunnel auth between peers in this prototype
signalingUrl=ws://127.0.0.1:18788/v1/ws spawnedSignaling=false
chunkSize=1048576 (1 MiB, spike-local; production EasyTransfer uses 4 MiB chunks) fragSize=262144
perChunkHash=BLAKE3 (@noble/hashes via ../ts/node_modules)
source=spike10.bin size=10485760 generated=false sha256=e5b844cc57f57094ea4585e235f36c78c1cd222262bb89d53c94dcb4d6b3e55d
sourceChunks=10
roomId=90f0afcce529f7289948d06c3503076a (swarm:true)
sourceDeviceId=ELpoLIrRNROXHotWiBqri9cCu4B3luyoGTLHNalNbm0
receiverADeviceId=EyW4UMKHGRbq4gPw78PImH9k5ePNsnZ55tH6l4CDV-Y
receiverBDeviceId=bI-GB9vocHemKimQzgfZSq90nfdvh7mOt4am0Q8DB2U
[Source] registered device_id=ELpoLIrRNROXHotWiBqri9cCu4B3luyoGTLHNalNbm0 alias=Swarm2Source
[ReceiverA] registered device_id=EyW4UMKHGRbq4gPw78PImH9k5ePNsnZ55tH6l4CDV-Y alias=Swarm2ReceiverA
[ReceiverB] registered device_id=bI-GB9vocHemKimQzgfZSq90nfdvh7mOt4am0Q8DB2U alias=Swarm2ReceiverB
[Source] room-created (swarm:true) room_id=90f0afcce529f7289948d06c3503076a
[room] all three members joined the swarm room
[seed] source->ReceiverA (unicast) chunks=0,2,4,6,8
[seed] source->ReceiverB (unicast) chunks=1,3,5,7,9
[ReceiverA] chunk 0 verified+written (bitmap=1000000000)
[ReceiverB] chunk 1 verified+written (bitmap=0100000000)
[ReceiverA] chunk 2 verified+written (bitmap=1010000000)
[ReceiverB] chunk 3 verified+written (bitmap=0101000000)
[ReceiverA] chunk 4 verified+written (bitmap=1010100000)
[ReceiverB] chunk 5 verified+written (bitmap=0101010000)
[ReceiverA] chunk 6 verified+written (bitmap=1010101000)
[ReceiverB] chunk 7 verified+written (bitmap=0101010100)
[ReceiverA] chunk 8 verified+written (bitmap=1010101010)
[ReceiverB] chunk 9 verified+written (bitmap=0101010101)
bitmapA_after_seed=1010101010
bitmapB_after_seed=0101010101
[ReceiverB] bitmap from EyW4UMKHGRbq4gPw78PImH9k5ePNsnZ55tH6l4CDV-Y: 1010101010
[Source] bitmap from EyW4UMKHGRbq4gPw78PImH9k5ePNsnZ55tH6l4CDV-Y: 1010101010
[Source] bitmap from bI-GB9vocHemKimQzgfZSq90nfdvh7mOt4am0Q8DB2U: 0101010101
[ReceiverA] bitmap from bI-GB9vocHemKimQzgfZSq90nfdvh7mOt4am0Q8DB2U: 0101010101
[peer] A<->B bitmap exchange: A=1010101010 B=0101010101
[peer] ReceiverB requests chunks 0,2,4,6,8 from ReceiverA
[ReceiverB] chunk 0 verified+written (bitmap=1101010101)
[ReceiverB] chunk 2 verified+written (bitmap=1111010101)
[ReceiverA] served fetch from bI-GB9vocHemKimQzgfZSq90nfdvh7mOt4am0Q8DB2U: indices=0,2,4,6,8
[ReceiverB] chunk 4 verified+written (bitmap=1111110101)
[ReceiverB] chunk 6 verified+written (bitmap=1111111101)
[ReceiverB] chunk 8 verified+written (bitmap=1111111111)
bitmapB_after_peer_fetch_from_A=1111111111
[peer] ReceiverA requests chunks 1,3,5,7,9 from ReceiverB
[ReceiverA] chunk 1 verified+written (bitmap=1110101010)
[ReceiverA] chunk 3 verified+written (bitmap=1111101010)
[ReceiverA] chunk 5 verified+written (bitmap=1111111010)
[ReceiverB] served fetch from EyW4UMKHGRbq4gPw78PImH9k5ePNsnZ55tH6l4CDV-Y: indices=1,3,5,7,9
[ReceiverA] chunk 7 verified+written (bitmap=1111111110)
[ReceiverA] chunk 9 verified+written (bitmap=1111111111)
[peer] A fetched odds from B via swarm relay
bitmapA_final=1111111111
bitmapB_final=1111111111
sha256Source=e5b844cc57f57094ea4585e235f36c78c1cd222262bb89d53c94dcb4d6b3e55d
sha256A=e5b844cc57f57094ea4585e235f36c78c1cd222262bb89d53c94dcb4d6b3e55d
sha256B=e5b844cc57f57094ea4585e235f36c78c1cd222262bb89d53c94dcb4d6b3e55d
sourceBytesSent=10485760
peerBytesFetchedByA=5242880
peerBytesFetchedByB=5242880
sourceSentEachChunkExactlyOnce=true
finalSha256A_matches_source=true
finalSha256B_matches_source=true
wallTimeMs=10744
RESULT: PASS
```

(`roomId` is random per run and `wallTimeMs` varies; device ids, hashes,
bitmaps and counters are deterministic. The spawn mode
(`SIGNALING_BIN=… SWARM2_PORT=18789 node swarm2.mjs`) was also exercised
once: same PASS shape including `spawnedSignaling=true`, and the spawned
child was killed on exit — nothing remained listening on 18789
afterwards.)

Independent check outside the script: PowerShell `Get-FileHash -Algorithm
SHA256` on the source and both outputs all give
`E5B844CC57F57094EA4585E235F36C78C1CD222262BB89D53C94DCB4D6B3E55D`
(10485760 B each), and a byte-by-byte compare against the source is equal
for both receivers.

Instrumentation semantics: `peerBytesFetchedByA/B` count **verified,
accepted** chunk payload bytes sourced from the other receiver only
(source-seeded chunks are not counted there); `sourceBytesSent` counts
each seeded chunk payload once, regardless of fragment count.

## Backward-compat smoke (default rooms unchanged, same binary on 18788)

Old flow against the new signaling on 18788 — Node receiver
(`../ts/receiver.mjs`, auto-accept) + Rust sender
`easy-transfer.exe send spike10.bin --browser --signaling ws://127.0.0.1:18788/v1/ws --wan-room <32hex> --wan-secret <32hex>`
with `ET_DATA_DIR=%APPDATA%\dev.easytransfer.desktop`. Captured result:

```
[easy-transfer] done: 1 file(s), 10485760 bytes sent (3 chunks), 0 chunks skipped via resume, 3.7 MB/s wire throughput in 2.82s
SENDER_EXIT=0
[receiver] transfer complete
RECEIVER_INNER_EXIT=0
RECEIVER_EXIT=0
SOURCE_SHA256=E5B844CC57F57094EA4585E235F36C78C1CD222262BB89D53C94DCB4D6B3E55D
OUT_FILE=…\et-swarm2-compat\out\spike10.bin SIZE=10485760 SHA256=E5B844CC57F57094EA4585E235F36C78C1CD222262BB89D53C94DCB4D6B3E55D MATCH=True
COMPAT_RESULT=PASS
```

This proves default (non-swarm) rooms behave as before on the new binary:
2-member cap/`room_full` text (also covered by the unchanged server test
`rooms_relay_flow_and_peer_left`), first-other-member relay, and the full
PAKE-tunnel browser transfer.

## Open production questions (updated by this increment)

- **Auth between receivers/source**: per-receiver PAKE tunnels to the
  source establish the trusted manifest; receiver↔receiver chunk fetch
  needs its own authenticated channel bound to the same transfer
  (pairing secret vs. source-issued per-receiver keys), plus authorization
  for who may join a swarm room at all (room-id secrecy alone is not
  authorization), and signed/trusted chunk-hash distribution.
- **Rust sender swarm mode**: create swarm room, run N role-B PAKE
  sessions (one per receiver), seed assignment driven by receiver bitmaps
  instead of fixed evens/odds, serve-stream changes to seed each byte
  once, source early-leave once every chunk is seeded ≥1×, and resume
  semantics when receivers hold complementary bitmaps.
- **Rarest-first**: bitmap gossip cadence (broadcast vs pairwise),
  request pipelining/cancellation, endgame duplication, churn (join/leave
  mid-transfer), and tit-for-tat — none exercised with only 2 receivers
  and sequential whole-list fetches.
- **Relay economics/abuse**: broadcast fan-out through signaling vs.
  direct peer transport; whether the signaling relay should carry
  receiver↔receiver chunk bytes at all beyond meta/bitmap-sized frames.
