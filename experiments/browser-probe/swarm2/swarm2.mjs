// EasyTransfer swarm increment 1 — swarm2 prototype over the REAL
// signaling server (multi-peer "swarm" rooms). PROTOTYPE ONLY.
//
// One Node process acts as all three peers (labelled honestly; these are
// NOT three OS processes / machines):
//   Source        creates a swarm room, seeds each chunk exactly once
//                  (evens -> ReceiverA, odds -> ReceiverB, unicast)
//   ReceiverA/B   join the swarm room, verify chunks before marking the
//                  bitmap / writing, exchange bitmaps (broadcast), then
//                  fetch missing chunks from each other (unicast)
// Chunk/bitmap logic mirrors ../swarm/swarm.mjs; register/hello framing
// is copied/adapted from ../ts/receiver.mjs (challenge -> signed register
// -> create-room/join-room -> relay), NOT imported from it.
//
// PROTOTYPE FRAMING inside relay `data` (NOT production wire, no PAKE /
// tunnel auth anywhere in this prototype):
//   outer: signaling JSON {type:"relay", room_id, to?, data}
//          where data = base64std( utf8( innerJSON ) )
//   inner: {p:"swarm2-prototype-v1", t:"meta"|"chunk-part"|"bitmap"|"fetch", ...}
//   chunk-part fragments carry base64 payload slices (FRAG_SIZE) so each
//   outer signaling frame stays well under the server's 1 MiB frame cap
//   (a raw 1 MiB chunk would not).
//
// Run (see README.md): start a swarm-capable signaling on PORT 18788, or
// set SIGNALING_BIN=<path to easy-transfer-signaling.exe> and this script
// spawns it itself (PORT/SWARM2_PORT, default 18788) and kills its child.
import { spawn } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import * as fs from 'node:fs';
import * as fsp from 'node:fs/promises';
import * as net from 'node:net';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';

import { ed25519 } from '../ts/node_modules/@noble/curves/ed25519.js';
import { sha256 } from '../ts/node_modules/@noble/hashes/sha2.js';
import { bytesToHex, concatBytes } from '../ts/node_modules/@noble/hashes/utils.js';

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const OUT_DIR = path.join(SCRIPT_DIR, 'out');
const EXPECTED_SIZE = 10485760; // 10 MiB
const CHUNK_SIZE = 1048576; // 1 MiB spike-local (production: 4 MiB)
const FRAG_SIZE = 262144; // 256 KiB payload per chunk-part frame (see header)
const PROTO_ID = 'swarm2-prototype-v1';
const PREFERRED = process.platform === 'win32'
  ? path.join(os.homedir(), 'AppData', 'Local', 'Temp', 'opencode', 'et-direct-phone', 'spike10.bin')
  : path.join(os.tmpdir(), 'et-swarm', 'spike10.bin');

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();

// Per-chunk hash: BLAKE3 via noble from ../ts/node_modules if reachable,
// else SHA-256 via node:crypto. Labelled honestly in the output header.
let blake3Fn = null;
try {
  const mod = await import('../ts/node_modules/@noble/hashes/blake3.js');
  if (typeof mod.blake3 === 'function') blake3Fn = mod.blake3;
} catch { blake3Fn = null; }
const HASH_NAME = blake3Fn ? 'BLAKE3' : 'SHA-256';
function hashChunk(buf) {
  if (blake3Fn) return bytesToHex(blake3Fn(buf));
  return createHash('sha256').update(buf).digest('hex');
}
function sha256Hex(buf) { return createHash('sha256').update(buf).digest('hex'); }
async function sha256File(p) {
  const h = createHash('sha256');
  for await (const c of fs.createReadStream(p)) h.update(c);
  return h.digest('hex');
}

// Deterministic pseudo-random bytes (mulberry32) — only if source absent
// (copied from ../swarm/swarm.mjs).
function generateDeterministic(size) {
  const buf = Buffer.alloc(size);
  let state = 0xE17A11C1;
  const next32 = () => {
    state |= 0; state = (state + 0x6D2B79F5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return (t ^ (t >>> 14)) >>> 0;
  };
  for (let i = 0; i < size; i += 4) {
    const v = next32();
    buf[i] = v & 0xff; if (i + 1 < size) buf[i + 1] = (v >>> 8) & 0xff;
    if (i + 2 < size) buf[i + 2] = (v >>> 16) & 0xff;
    if (i + 3 < size) buf[i + 3] = (v >>> 24) & 0xff;
  }
  return buf;
}

async function resolveSource() {
  const arg = process.argv[2];
  if (arg) { const p = path.resolve(arg); return { path: p, data: await fsp.readFile(p), generated: false }; }
  try {
    const st = await fsp.stat(PREFERRED);
    if (st.isFile() && st.size === EXPECTED_SIZE) {
      return { path: PREFERRED, data: await fsp.readFile(PREFERRED), generated: false };
    }
    if (st.isFile()) console.log(`warn=preferred source exists with unexpected size ${st.size}; generating deterministic local copy`);
  } catch { /* absent -> generate below */ }
  const data = generateDeterministic(EXPECTED_SIZE);
  let dest = PREFERRED;
  try {
    await fsp.mkdir(path.dirname(dest), { recursive: true });
    await fsp.writeFile(dest, data);
  } catch {
    dest = path.join(SCRIPT_DIR, 'spike10.generated.bin');
    await fsp.writeFile(dest, data);
  }
  return { path: dest, data, generated: true };
}

// ===========================================================================
// Base64 helpers copied/adapted from ../ts/receiver.mjs (pure JS; standard
// padded for register/relay, URL-safe no-pad for device_id).
// ===========================================================================

const B64_STD = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
const B64_REVERSE = (() => {
  const m = new Map();
  for (let i = 0; i < B64_STD.length; i++) m.set(B64_STD[i], i);
  return m;
})();

function b64EncodeStd(bytes) {
  let out = '';
  for (let i = 0; i < bytes.length; i += 3) {
    const b0 = bytes[i];
    const b1 = i + 1 < bytes.length ? bytes[i + 1] : 0;
    const b2 = i + 2 < bytes.length ? bytes[i + 2] : 0;
    out += B64_STD[b0 >> 2];
    out += B64_STD[((b0 & 0x03) << 4) | (b1 >> 4)];
    out += i + 1 < bytes.length ? B64_STD[((b1 & 0x0f) << 2) | (b2 >> 6)] : '=';
    out += i + 2 < bytes.length ? B64_STD[b2 & 0x3f] : '=';
  }
  return out;
}

function b64DecodeStd(text) {
  const clean = String(text).replace(/\s+/g, '');
  if (clean.length % 4 !== 0) {
    const padded = clean + '='.repeat((4 - (clean.length % 4)) % 4);
    return b64DecodeStd(padded);
  }
  const bytes = [];
  for (let i = 0; i < clean.length; i += 4) {
    const c0 = clean[i];
    const c1 = clean[i + 1];
    const c2 = clean[i + 2];
    const c3 = clean[i + 3];
    const v = (c) => (c === '=' ? 0 : B64_REVERSE.get(c));
    if (v(c0) === undefined || v(c1) === undefined || v(c2) === undefined || v(c3) === undefined) {
      throw new Error('invalid standard base64 character');
    }
    const triple = (v(c0) << 18) | (v(c1) << 12) | (v(c2) << 6) | v(c3);
    bytes.push((triple >> 16) & 0xff);
    if (c2 !== '=') bytes.push((triple >> 8) & 0xff);
    if (c3 !== '=') bytes.push(triple & 0xff);
  }
  return new Uint8Array(bytes);
}

function b64EncodeUrlNoPad(bytes) {
  return b64EncodeStd(bytes).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '');
}

// ===========================================================================
// Identity: Ed25519 keypair from a fixed seed byte (SPIKE ONLY, as in
// receiver.mjs's PROBE_SEED_HEX). device_id derivation mirrors
// signaling.rs / receiver.mjs: base64url-nopad(sha256(pubkey)).
// ===========================================================================

function makeIdentity(seedByte, alias) {
  const seed = new Uint8Array(32).fill(seedByte); // SPIKE ONLY
  const pubkeyBytes = ed25519.getPublicKey(seed);
  const deviceId = b64EncodeUrlNoPad(sha256(pubkeyBytes));
  return { seed, pubkeyBytes, deviceId, alias };
}

// ===========================================================================
// Optional signaling spawn (SIGNALING_BIN) + port readiness probe.
// ===========================================================================

let spawnedChild = null;
let spawnedExited = false;

function tryConnectTcp(port) {
  return new Promise((resolve) => {
    const s = net.connect({ host: '127.0.0.1', port }, () => { s.end(); resolve(true); });
    s.once('error', () => resolve(false));
    s.setTimeout(300, () => { s.destroy(); resolve(false); });
  });
}

async function waitForPort(port, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (await tryConnectTcp(port)) return true;
    await new Promise((r) => setTimeout(r, 100));
  }
  return false;
}

async function maybeSpawnSignaling(port) {
  const binEnv = process.env.SIGNALING_BIN;
  if (!binEnv) return false;
  const binPath = path.resolve(binEnv);
  try { await fsp.stat(binPath); } catch {
    throw new Error(`SIGNALING_BIN not found: ${binPath} (build it first; see README.md)`);
  }
  const child = spawn(binPath, [], {
    env: { ...process.env, PORT: String(port) },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  spawnedChild = child;
  spawnedExited = false;
  child.stdout.on('data', (d) => process.stdout.write(`[signaling] ${d}`));
  child.stderr.on('data', (d) => process.stderr.write(`[signaling] ${d}`));
  child.on('exit', (code, signal) => {
    spawnedExited = true;
    console.log(`[signaling] spawned binary exited code=${code} signal=${signal}`);
  });
  const up = await waitForPort(port, 5000);
  if (!up) throw new Error(`spawned signaling did not listen on port ${port} within 5s (bin=${binPath})`);
  if (spawnedExited) {
    // Port answered but our child died (e.g. bind conflict): a server is
    // already running there; use it and do not claim/kill it.
    console.log(`[signaling] note: spawned SIGNALING_BIN exited but port ${port} is reachable — using pre-existing server`);
    spawnedChild = null;
    return false;
  }
  console.log(`[signaling] spawned SIGNALING_BIN=${binPath} PORT=${port} pid=${child.pid}`);
  return true;
}

// ===========================================================================
// Receiver state (mirrors swarm.mjs Receiver acceptChunk semantics):
// per-chunk hash verified BEFORE the bitmap bit is marked / bytes written.
// ===========================================================================

class ReceiverState {
  constructor(name, outPath) {
    this.name = name;
    this.outPath = outPath;
    this.fileSize = 0;
    this.numChunks = 0;
    this.chunkHashes = null;
    this.bitmap = [];
    this.handle = null;
    this.metaReady = null; // promise for file-open init (race guard)
    this.pending = new Map(); // index -> {parts, got, frags}
    this.peerDeviceId = null; // set by main; peer-sourced verified bytes
    this.peerBytesFetched = 0;
  }

  chunkLen(i) { return Math.min(CHUNK_SIZE, this.fileSize - i * CHUNK_SIZE); }
  bits() { return this.bitmap.map((b) => (b ? '1' : '0')).join(''); }
  countSet() { return this.bitmap.filter(Boolean).length; }

  async onMeta(meta) {
    if (this.chunkHashes) return; // idempotent
    this.fileSize = meta.fileSize;
    this.numChunks = meta.numChunks;
    this.chunkHashes = meta.chunkHashes;
    this.bitmap = new Array(meta.numChunks).fill(false);
    this.metaReady = (async () => {
      this.handle = await fsp.open(this.outPath, 'w+');
      await this.handle.truncate(this.fileSize); // plain preallocated file, spike-only staging
    })();
    await this.metaReady;
  }

  // Returns only after verify+write on the completing fragment.
  async acceptPart(part, from) {
    await this.metaReady;
    const idx = part.index;
    if (!this.chunkHashes || idx < 0 || idx >= this.numChunks) {
      throw new Error(`${this.name}: chunk-part out of range index=${idx}`);
    }
    const len = this.chunkLen(idx);
    const frags = Math.ceil(len / FRAG_SIZE);
    if (part.frags !== frags) throw new Error(`${this.name}: chunk ${idx} frags=${part.frags}, expected ${frags}`);
    const payload = b64DecodeStd(part.dataB64);
    const expectLen = Math.min(FRAG_SIZE, len - part.frag * FRAG_SIZE);
    if (payload.length !== expectLen) {
      throw new Error(`${this.name}: chunk ${idx} frag ${part.frag} len=${payload.length}, expected ${expectLen}`);
    }
    let entry = this.pending.get(idx);
    if (!entry) { entry = { parts: new Array(frags).fill(null), got: 0, frags }; this.pending.set(idx, entry); }
    if (entry.parts[part.frag]) return; // duplicate fragment, ignore
    entry.parts[part.frag] = payload;
    entry.got += 1;
    if (entry.got < frags) return;

    const full = concatBytes(...entry.parts);
    this.pending.delete(idx);
    if (full.length !== len || hashChunk(full) !== this.chunkHashes[idx]) {
      // Verify BEFORE marking bitmap / writing (swarm.mjs acceptChunk).
      throw new Error(`${this.name}: chunk ${idx} ${HASH_NAME} mismatch — discarded, bitmap NOT marked`);
    }
    await this.handle.write(full, 0, full.length, idx * CHUNK_SIZE);
    this.bitmap[idx] = true;
    if (from === this.peerDeviceId) this.peerBytesFetched += full.length;
    console.log(`[${this.name}] chunk ${idx} verified+written (bitmap=${this.bits()})`);
  }

  async readChunk(index) {
    const len = this.chunkLen(index);
    const buf = Buffer.alloc(len);
    const { bytesRead } = await this.handle.read(buf, 0, len, index * CHUNK_SIZE);
    if (bytesRead !== len) throw new Error(`${this.name} short read chunk ${index}: ${bytesRead}/${len}`);
    return buf;
  }

  async close() {
    if (this.handle) { await this.handle.close().catch(() => {}); this.handle = null; }
  }
}

// ===========================================================================
// Signaling peer (one per acting node). Control state is recorded on
// every message so the sequencer can poll conditions race-free.
// ===========================================================================

const allNodes = [];

class ProtoNode {
  constructor(name, identity, signalingUrl, roomId, receiver = null) {
    this.name = name;
    this.identity = identity;
    this.deviceId = identity.deviceId;
    this.alias = identity.alias;
    this.signalingUrl = signalingUrl;
    this.roomId = roomId;
    this.receiver = receiver;
    this.ws = null;
    this.closing = false;
    this.fatalError = null;
    this.challengeNonce = null;
    this.registered = false;
    this.roomCreated = false;
    this.joinedPeers = new Set();
    this.leftCount = 0;
    this.errors = [];
    this.peerBitmaps = new Map(); // deviceId -> bits string
    allNodes.push(this);
  }

  fail(err) {
    if (!this.fatalError) this.fatalError = err;
    console.error(`[${this.name}] FATAL: ${err && err.stack ? err.stack : err}`);
  }

  sendJson(v) {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) {
      throw new Error(`${this.name}: websocket not open`);
    }
    this.ws.send(JSON.stringify(v));
  }

  // PROTOTYPE framing (see header): inner JSON, base64'd into relay data.
  // `to` = device_id for unicast via the swarm relay delta; null = broadcast.
  sendProto(inner, to = null) {
    const body = { p: PROTO_ID, from: this.deviceId, ...inner };
    const data = b64EncodeStd(textEncoder.encode(JSON.stringify(body)));
    const envelope = { v: 1, type: 'relay', room_id: this.roomId, data };
    if (to) envelope.to = to;
    const text = JSON.stringify(envelope);
    if (text.length >= 1048576) {
      throw new Error(`${this.name}: prototype frame ${text.length}B would exceed server 1 MiB frame cap`);
    }
    this.sendJson(envelope);
  }

  async onProto(msg) {
    const from = msg.from;
    const inner = JSON.parse(textDecoder.decode(b64DecodeStd(String(msg.data).trim())));
    if (!inner || inner.p !== PROTO_ID) throw new Error(`${this.name}: bad inner proto from=${from}`);
    switch (inner.t) {
      case 'meta':
        if (this.receiver) await this.receiver.onMeta(inner);
        break;
      case 'chunk-part':
        if (!this.receiver) throw new Error(`${this.name}: chunk-part received by non-receiver`);
        await this.receiver.acceptPart(inner, from);
        break;
      case 'bitmap':
        this.peerBitmaps.set(from, inner.bits);
        console.log(`[${this.name}] bitmap from ${from}: ${inner.bits}`);
        break;
      case 'fetch':
        await this.serveFetch(inner, from);
        break;
      default:
        console.log(`[${this.name}] ignoring unknown inner t=${inner.t} from=${from}`);
    }
  }

  async serveFetch(inner, from) {
    if (!this.receiver) throw new Error(`${this.name}: fetch received by non-receiver`);
    await this.receiver.metaReady;
    for (const idx of inner.indices) {
      if (!this.receiver.bitmap[idx]) {
        throw new Error(`${this.name}: asked to serve chunk ${idx} it does not hold`);
      }
      const payload = await this.receiver.readChunk(idx);
      const frags = Math.ceil(payload.length / FRAG_SIZE);
      for (let frag = 0; frag < frags; frag++) {
        const slice = payload.subarray(frag * FRAG_SIZE, Math.min(payload.length, (frag + 1) * FRAG_SIZE));
        this.sendProto({
          t: 'chunk-part', index: idx, frag, frags,
          dataB64: b64EncodeStd(slice),
        }, from); // unicast back to the requester
      }
    }
    console.log(`[${this.name}] served fetch from ${from}: indices=${inner.indices.join(',')}`);
  }

  onSignalingMessage(msg) {
    if (!msg || typeof msg !== 'object') return;
    const type = typeof msg.type === 'string' ? msg.type : '';
    switch (type) {
      case 'challenge': this.challengeNonce = msg.nonce; break;
      case 'registered': this.registered = true; break;
      case 'room-created': this.roomCreated = true; break;
      case 'room-peer-joined':
        if (typeof msg.peer_device_id === 'string' && msg.peer_device_id && msg.peer_device_id !== this.deviceId) {
          this.joinedPeers.add(msg.peer_device_id);
        }
        break;
      case 'room-peer-left': this.leftCount += 1; break;
      case 'error': {
        const err = new Error(`signaling error code=${msg.code} message=${msg.message}`);
        this.errors.push(msg);
        this.fail(err);
        break;
      }
      case 'relay':
        this.onProto(msg).catch((e) => this.fail(e));
        break;
      default: break; // pong etc.
    }
  }

  async connect() {
    const ws = new WebSocket(this.signalingUrl);
    this.ws = ws;
    ws.addEventListener('message', (event) => {
      try {
        const text = typeof event.data === 'string' ? event.data
          : textDecoder.decode(event.data instanceof Uint8Array ? event.data : new Uint8Array(event.data));
        this.onSignalingMessage(JSON.parse(text));
      } catch (e) {
        this.fail(e);
      }
    });
    ws.addEventListener('error', () => {
      if (!this.closing) this.fail(new Error(`${this.name}: signaling websocket error`));
    });
    ws.addEventListener('close', () => {
      if (!this.closing) this.fail(new Error(`${this.name}: signaling websocket closed by server`));
    });
    await waitFor(
      () => ws.readyState === WebSocket.OPEN && this.challengeNonce,
      `${this.name} challenge`, 10000,
    );
    // Register/hello framing copied from receiver.mjs SignalingClient.connect.
    const ts = Math.floor(Date.now() / 1000);
    const sigMsg = `${this.challengeNonce}|${this.deviceId}|${this.alias}|${ts}`;
    const sig = ed25519.sign(textEncoder.encode(sigMsg), this.identity.seed);
    this.sendJson({
      type: 'register',
      device_id: this.deviceId,
      pubkey: b64EncodeStd(this.identity.pubkeyBytes),
      alias: this.alias,
      device_type: 'browser',
      version: '1.0',
      caps: ['wan-tunnel'],
      ts,
      sig: b64EncodeStd(sig),
    });
    await waitFor(() => this.registered, `${this.name} registered`, 10000);
    console.log(`[${this.name}] registered device_id=${this.deviceId} alias=${this.alias}`);
  }

  close() {
    this.closing = true;
    try { this.ws?.close(); } catch { /* already closing */ }
  }
}

async function waitFor(cond, label, timeoutMs = 30000) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    for (const n of allNodes) if (n.fatalError) throw n.fatalError;
    let ok = false;
    try { ok = !!cond(); } catch { ok = false; }
    if (ok) return;
    if (Date.now() >= deadline) throw new Error(`timeout waiting for ${label}`);
    await new Promise((r) => setTimeout(r, 10));
  }
}

// ===========================================================================
// Sequencer (single process acting as Source + ReceiverA + ReceiverB).
// ===========================================================================

async function run() {
  const t0 = performance.now();

  // Signaling endpoint: SIGNALING_URL wins; else SWARM2_PORT (default 18788).
  let signalingUrl = process.env.SIGNALING_URL || null;
  let port = Number(process.env.SWARM2_PORT || 18788);
  if (signalingUrl) {
    try { const u = new URL(signalingUrl); if (u.port) port = Number(u.port); } catch { /* keep default */ }
  } else {
    signalingUrl = `ws://127.0.0.1:${port}/v1/ws`;
  }
  const spawned = await maybeSpawnSignaling(port);

  const src = await resolveSource();
  const fileSize = src.data.length;
  const numChunks = Math.ceil(fileSize / CHUNK_SIZE);
  const chunkHashes = [];
  for (let i = 0; i < numChunks; i++) {
    chunkHashes.push(hashChunk(src.data.subarray(i * CHUNK_SIZE, Math.min(fileSize, (i + 1) * CHUNK_SIZE))));
  }
  const fileSha256 = sha256Hex(src.data);
  const roomId = randomBytes(16).toString('hex'); // 32 hex chars, like receiver.mjs rooms

  const sourceId = makeIdentity(0x11, 'Swarm2Source');
  const idA = makeIdentity(0x22, 'Swarm2ReceiverA');
  const idB = makeIdentity(0x33, 'Swarm2ReceiverB');

  console.log('EasyTransfer swarm2 prototype over REAL signaling (single Node process acting as Source + ReceiverA + ReceiverB)');
  console.log('PROTOTYPE framing inside relay data only — NOT production wire; no PAKE/tunnel auth between peers in this prototype');
  console.log(`signalingUrl=${signalingUrl} spawnedSignaling=${spawned}`);
  console.log(`chunkSize=${CHUNK_SIZE} (1 MiB, spike-local; production EasyTransfer uses 4 MiB chunks) fragSize=${FRAG_SIZE}`);
  console.log(`perChunkHash=${HASH_NAME}${blake3Fn ? ' (@noble/hashes via ../ts/node_modules)' : ' (node:crypto fallback)'}`);
  console.log(`source=${path.basename(src.path)} size=${fileSize} generated=${src.generated} sha256=${fileSha256}`);
  console.log(`sourceChunks=${numChunks}`);
  console.log(`roomId=${roomId} (swarm:true)`);
  console.log(`sourceDeviceId=${sourceId.deviceId}`);
  console.log(`receiverADeviceId=${idA.deviceId}`);
  console.log(`receiverBDeviceId=${idB.deviceId}`);

  await fsp.mkdir(OUT_DIR, { recursive: true });
  const recvA = new ReceiverState('ReceiverA', path.join(OUT_DIR, 'receiver-a.bin'));
  const recvB = new ReceiverState('ReceiverB', path.join(OUT_DIR, 'receiver-b.bin'));
  recvA.peerDeviceId = idB.deviceId;
  recvB.peerDeviceId = idA.deviceId;

  const source = new ProtoNode('Source', sourceId, signalingUrl, roomId, null);
  const nodeA = new ProtoNode('ReceiverA', idA, signalingUrl, roomId, recvA);
  const nodeB = new ProtoNode('ReceiverB', idB, signalingUrl, roomId, recvB);

  await source.connect();
  await nodeA.connect();
  await nodeB.connect();

  // Source creates the swarm room; A and B join.
  source.sendJson({ type: 'create-room', room_id: roomId, swarm: true });
  await waitFor(() => source.roomCreated, 'source room-created', 10000);
  console.log(`[Source] room-created (swarm:true) room_id=${roomId}`);

  nodeA.sendJson({ type: 'join-room', room_id: roomId });
  await waitFor(() => nodeA.joinedPeers.has(sourceId.deviceId) && source.joinedPeers.has(idA.deviceId),
    'A joined / source notified of A', 10000);

  nodeB.sendJson({ type: 'join-room', room_id: roomId });
  await waitFor(() => nodeB.joinedPeers.has(sourceId.deviceId)
    && source.joinedPeers.has(idB.deviceId)
    && nodeA.joinedPeers.has(idB.deviceId),
  'B joined / all notified', 10000);
  console.log('[room] all three members joined the swarm room');

  let sourceBytesSent = 0;
  const sentIndices = [];
  const counters = { sourceBytesSent: 0, peerBytesFetchedByA: 0, peerBytesFetchedByB: 0 };

  // Meta broadcast (no `to`): swarm-room broadcast to A and B.
  source.sendProto({
    t: 'meta', fileSize, chunkSize: CHUNK_SIZE, numChunks, chunkHashes, fileSha256,
  });
  await waitFor(() => recvA.chunkHashes && recvB.chunkHashes, 'receivers got meta', 10000);

  // Phase 1: source seeds each chunk exactly once — evens unicast to A,
  // odds unicast to B — each chunk sent as FRAG_SIZE chunk-part frames.
  async function seedChunk(toDeviceId, index) {
    const payload = src.data.subarray(index * CHUNK_SIZE, Math.min(fileSize, (index + 1) * CHUNK_SIZE));
    const frags = Math.ceil(payload.length / FRAG_SIZE);
    for (let frag = 0; frag < frags; frag++) {
      const slice = payload.subarray(frag * FRAG_SIZE, Math.min(payload.length, (frag + 1) * FRAG_SIZE));
      source.sendProto({
        t: 'chunk-part', index, frag, frags, dataB64: b64EncodeStd(slice),
      }, toDeviceId);
    }
    counters.sourceBytesSent += payload.length;
    sentIndices.push(index);
  }
  const evens = [];
  const odds = [];
  for (let i = 0; i < numChunks; i++) (i % 2 === 0 ? evens : odds).push(i);
  for (const i of evens) await seedChunk(idA.deviceId, i);
  for (const i of odds) await seedChunk(idB.deviceId, i);
  console.log(`[seed] source->ReceiverA (unicast) chunks=${evens.join(',')}`);
  console.log(`[seed] source->ReceiverB (unicast) chunks=${odds.join(',')}`);

  await waitFor(
    () => evens.every((i) => recvA.bitmap[i]) && recvA.countSet() === evens.length,
    'A seeded bitmap complete', 30000);
  await waitFor(
    () => odds.every((i) => recvB.bitmap[i]) && recvB.countSet() === odds.length,
    'B seeded bitmap complete', 30000);
  console.log(`bitmapA_after_seed=${recvA.bits()}`);
  console.log(`bitmapB_after_seed=${recvB.bits()}`);

  // Phase 2a: bitmap exchange (broadcast, no `to`).
  nodeA.sendProto({ t: 'bitmap', bits: recvA.bits() });
  nodeB.sendProto({ t: 'bitmap', bits: recvB.bits() });
  await waitFor(() => nodeA.peerBitmaps.get(idB.deviceId) === recvB.bits()
    && nodeB.peerBitmaps.get(idA.deviceId) === recvA.bits(),
  'A<->B bitmap exchange', 10000);
  console.log(`[peer] A<->B bitmap exchange: A=${nodeB.peerBitmaps.get(idA.deviceId)} B=${nodeA.peerBitmaps.get(idB.deviceId)}`);

  // Missing lists derived from the *exchanged* bitmap strings.
  const bitsFromA = nodeB.peerBitmaps.get(idA.deviceId);
  const bitsFromB = nodeA.peerBitmaps.get(idB.deviceId);
  const missingForB = [];
  const missingForA = [];
  for (let i = 0; i < numChunks; i++) {
    if (bitsFromA[i] === '1' && bitsFromB[i] !== '1') missingForB.push(i);
    if (bitsFromB[i] === '1' && bitsFromA[i] !== '1') missingForA.push(i);
  }

  // Phase 2b: B fetches missing evens from A (unicast fetch; A unicasts
  // chunk-parts back). A's serveFetch runs autonomously on message.
  console.log(`[peer] ReceiverB requests chunks ${missingForB.join(',')} from ReceiverA`);
  nodeB.sendProto({ t: 'fetch', indices: missingForB }, idA.deviceId);
  await waitFor(() => recvB.countSet() === numChunks, 'B complete after peer fetch from A', 30000);
  console.log(`bitmapB_after_peer_fetch_from_A=${recvB.bits()}`);

  // Phase 2c: A fetches missing odds from B.
  console.log(`[peer] ReceiverA requests chunks ${missingForA.join(',')} from ReceiverB`);
  nodeA.sendProto({ t: 'fetch', indices: missingForA }, idB.deviceId);
  await waitFor(() => recvA.countSet() === numChunks, 'A complete after peer fetch from B', 30000);
  console.log(`[peer] A fetched odds from B via swarm relay`);

  await recvA.close();
  await recvB.close();
  counters.peerBytesFetchedByA = recvA.peerBytesFetched;
  counters.peerBytesFetchedByB = recvB.peerBytesFetched;

  // Phase 3: whole-file verify.
  const shaA = await sha256File(recvA.outPath);
  const shaB = await sha256File(recvB.outPath);
  const matchA = shaA === fileSha256;
  const matchB = shaB === fileSha256;
  const uniqSent = new Set(sentIndices).size === sentIndices.length;
  const ok = uniqSent && counters.sourceBytesSent === fileSize && matchA && matchB
    && recvA.bits() === '1'.repeat(numChunks) && recvB.bits() === '1'.repeat(numChunks);

  console.log(`bitmapA_final=${recvA.bits()}`);
  console.log(`bitmapB_final=${recvB.bits()}`);
  console.log(`sha256Source=${fileSha256}`);
  console.log(`sha256A=${shaA}`);
  console.log(`sha256B=${shaB}`);
  console.log(`sourceBytesSent=${counters.sourceBytesSent}`);
  console.log(`peerBytesFetchedByA=${counters.peerBytesFetchedByA}`);
  console.log(`peerBytesFetchedByB=${counters.peerBytesFetchedByB}`);
  console.log(`sourceSentEachChunkExactlyOnce=${uniqSent && counters.sourceBytesSent === fileSize}`);
  console.log(`finalSha256A_matches_source=${matchA}`);
  console.log(`finalSha256B_matches_source=${matchB}`);
  console.log(`wallTimeMs=${Math.round(performance.now() - t0)}`);
  console.log(ok ? 'RESULT: PASS' : 'RESULT: FAIL');
  return ok;
}

run()
  .then((ok) => { process.exitCode = ok ? 0 : 1; })
  .catch((e) => {
    console.error(`RESULT: FAIL (${e && e.stack ? e.stack : e})`);
    process.exitCode = 1;
  })
  .finally(async () => {
    for (const n of allNodes) n.close();
    if (spawnedChild && !spawnedExited) {
      try { spawnedChild.kill(); } catch { /* already gone */ }
    }
    // Brief settle so spawned-child / socket-close logs flush before exit
    // is reported by the shell (process exits when the loop drains).
    await new Promise((r) => setTimeout(r, 50));
  });
