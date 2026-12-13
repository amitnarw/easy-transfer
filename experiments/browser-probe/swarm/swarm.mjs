// EasyTransfer 1->N swarm spike — PROTOTYPE ONLY.
// Proves chunk/bitmap exchange logic over loopback TCP in one Node process:
//   source seeds each chunk exactly once (evens->A, odds->B), then A<->B
//   directly exchange bitmaps and fetch missing chunks from each other.
// NO signaling/NAT/WebRTC, NO rarest-first across >2 peers, NO production
// transport decision. Spike chunk size is 1 MiB; production uses 4 MiB
// (docs/06-transfer-protocol.md). Run: node swarm.mjs
import { createHash } from 'node:crypto';
import * as fs from 'node:fs';
import * as fsp from 'node:fs/promises';
import * as net from 'node:net';
import * as os from 'node:os';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const OUT_DIR = path.join(SCRIPT_DIR, 'out');
const EXPECTED_SIZE = 10485760; // 10 MiB
const CHUNK_SIZE = 1048576; // 1 MiB spike-local (production: 4 MiB)
const MAX_FRAME = 4 * 1024 * 1024;
const PREFERRED = process.platform === 'win32'
  ? path.join(os.homedir(), 'AppData', 'Local', 'Temp', 'opencode', 'et-direct-phone', 'spike10.bin')
  : path.join(os.tmpdir(), 'et-swarm', 'spike10.bin');

const T = { META: 1, CHUNK: 2, BITMAP: 3, REQUEST: 4, DONE: 5 };

// Per-chunk hash: BLAKE3 via noble hashes already under ../ts/node_modules if
// reachable, else SHA-256 via node:crypto. Labelled honestly at runtime.
let blake3Fn = null;
try {
  const mod = await import('../ts/node_modules/@noble/hashes/blake3.js');
  if (typeof mod.blake3 === 'function') blake3Fn = mod.blake3;
} catch { blake3Fn = null; }
const HASH_NAME = blake3Fn ? 'BLAKE3' : 'SHA-256';
function hashChunk(buf) {
  if (blake3Fn) return Buffer.from(blake3Fn(buf)).toString('hex');
  return createHash('sha256').update(buf).digest('hex');
}
function sha256Hex(buf) { return createHash('sha256').update(buf).digest('hex'); }
async function sha256File(p) {
  const h = createHash('sha256');
  for await (const c of fs.createReadStream(p)) h.update(c);
  return h.digest('hex');
}

// Deterministic pseudo-random bytes (mulberry32) — only used if source absent.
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

// --- length-prefixed framing: [u32BE bodyLen][u8 type][payload] ---
const openSockets = new Set();
class FrameConn {
  constructor(socket) {
    this.socket = socket;
    this.buf = Buffer.alloc(0);
    this.queue = [];
    this.waiters = [];
    this.closedErr = null;
    socket.on('data', (c) => this.#onData(c));
    socket.on('error', (e) => this.#fail(e));
    socket.on('close', () => { this.#fail(new Error('socket closed')); openSockets.delete(socket); });
    openSockets.add(socket);
  }
  #fail(err) {
    if (!this.closedErr) this.closedErr = err;
    for (const w of this.waiters.splice(0)) w.reject(this.closedErr);
  }
  #onData(chunk) {
    this.buf = this.buf.length ? Buffer.concat([this.buf, chunk]) : chunk;
    while (this.buf.length >= 4) {
      const len = this.buf.readUInt32BE(0);
      if (len < 1 || len > MAX_FRAME) return this.#fail(new Error(`bad frame length ${len}`));
      if (this.buf.length < 4 + len) break;
      const body = this.buf.subarray(4, 4 + len);
      this.buf = this.buf.subarray(4 + len);
      const frame = { type: body[0], body: Buffer.from(body.subarray(1)) };
      const w = this.waiters.shift();
      if (w) w.resolve(frame); else this.queue.push(frame);
    }
  }
  recv() {
    if (this.queue.length) return Promise.resolve(this.queue.shift());
    if (this.closedErr && this.socket.destroyed) return Promise.reject(this.closedErr);
    return new Promise((resolve, reject) => this.waiters.push({ resolve, reject }));
  }
  send(type, payload = Buffer.alloc(0)) {
    const body = Buffer.concat([Buffer.from([type]), payload]);
    const head = Buffer.alloc(4); head.writeUInt32BE(body.length, 0);
    return new Promise((resolve, reject) =>
      this.socket.write(Buffer.concat([head, body]), (e) => (e ? reject(e) : resolve())));
  }
  end() { try { this.socket.end(); } catch { /* ignore */ } }
}

function connect(port) {
  return new Promise((resolve, reject) => {
    const s = net.connect({ host: '127.0.0.1', port }, () => resolve(s));
    s.once('error', reject);
  });
}
async function listen(handler) {
  const server = net.createServer(handler);
  await new Promise((res, rej) => { server.once('error', rej); server.listen(0, '127.0.0.1', res); });
  return { server, port: server.address().port };
}
async function closeServer(server) {
  for (const s of [...openSockets]) s.destroy();
  await new Promise((res) => server.close(() => res()));
}
function idxBuf(i) { const b = Buffer.alloc(4); b.writeUInt32BE(i, 0); return b; }
function chunkBody(i, payload) { return Buffer.concat([idxBuf(i), payload]); }
function parseChunkBody(body) { return { index: body.readUInt32BE(0), payload: body.subarray(4) }; }
function expectType(frame, type, what) {
  if (frame.type !== type) throw new Error(`expected ${what} (type ${type}), got type ${frame.type}`);
}

class Receiver {
  constructor(id, outPath, fileSize, numChunks) {
    this.id = id; this.outPath = outPath;
    this.fileSize = fileSize; this.numChunks = numChunks;
    this.bitmap = new Array(numChunks).fill(false);
    this.chunkHashes = null; this.handle = null;
  }
  chunkLen(i) { return Math.min(CHUNK_SIZE, this.fileSize - i * CHUNK_SIZE); }
  bits() { return this.bitmap.map((b) => (b ? '1' : '0')).join(''); }
  async open() {
    this.handle = await fsp.open(this.outPath, 'w+');
    await this.handle.truncate(this.fileSize); // plain preallocated file, spike-only staging
  }
  async close() { if (this.handle) { await this.handle.close(); this.handle = null; } }
  // Returns true only if per-chunk hash verifies; bitmap marked only then.
  async acceptChunk(index, payload) {
    if (index < 0 || index >= this.numChunks) return false;
    if (payload.length !== this.chunkLen(index)) return false;
    if (!this.chunkHashes || hashChunk(payload) !== this.chunkHashes[index]) return false;
    await this.handle.write(payload, 0, payload.length, index * CHUNK_SIZE);
    this.bitmap[index] = true;
    return true;
  }
  async readChunk(index) {
    const len = this.chunkLen(index);
    const buf = Buffer.alloc(len);
    const { bytesRead } = await this.handle.read(buf, 0, len, index * CHUNK_SIZE);
    if (bytesRead !== len) throw new Error(`${this.id} short read chunk ${index}: ${bytesRead}/${len}`);
    return buf;
  }
}

async function main() {
  const t0 = performance.now();
  const src = await resolveSource();
  const fileSize = src.data.length;
  const numChunks = Math.ceil(fileSize / CHUNK_SIZE);
  const chunkHashes = [];
  for (let i = 0; i < numChunks; i++) {
    chunkHashes.push(hashChunk(src.data.subarray(i * CHUNK_SIZE, Math.min(fileSize, (i + 1) * CHUNK_SIZE))));
  }
  const fileSha256 = sha256Hex(src.data);
  console.log('EasyTransfer 1->N swarm spike (prototype-only, loopback TCP, single Node process)');
  console.log(`chunkSize=${CHUNK_SIZE} (1 MiB, spike-local; production EasyTransfer uses 4 MiB chunks)`);
  console.log(`perChunkHash=${HASH_NAME}${blake3Fn ? ' (@noble/hashes via ../ts/node_modules)' : ' (node:crypto fallback)'}`);
  console.log(`source=${path.basename(src.path)} size=${fileSize} generated=${src.generated} sha256=${fileSha256}`);
  console.log(`sourceChunks=${numChunks}`);

  await fsp.mkdir(OUT_DIR, { recursive: true });
  const A = new Receiver('A', path.join(OUT_DIR, 'receiver-a.bin'), fileSize, numChunks);
  const B = new Receiver('B', path.join(OUT_DIR, 'receiver-b.bin'), fileSize, numChunks);
  await A.open(); await B.open();

  const meta = JSON.stringify({
    sender: 'source', fileSize, chunkSize: CHUNK_SIZE, numChunks, chunkHashes, fileSha256,
  });
  const counters = {
    sourceBytesSent: 0, peerBytesFetchedByA: 0, peerBytesFetchedByB: 0,
    peerWireBytesByB_inclFailedAttempt: 0, peerFetchAttemptsByB: 0, failedPeerChunkAttempts: 0,
  };
  const sentIndices = [];
  let ok = true;

  // Phase 1: source seeds each chunk exactly once (evens->A, odds->B).
  async function seed(receiver, indices, label) {
    let done; const doneP = new Promise((r) => { done = r; });
    let handlerErr = null;
    const { server, port } = await listen((socket) => {
      const conn = new FrameConn(socket);
      (async () => {
        const m = await conn.recv(); expectType(m, T.META, 'META');
        const j = JSON.parse(m.body.toString('utf8'));
        if (j.fileSize !== fileSize || j.numChunks !== numChunks ||
            JSON.stringify(j.chunkHashes) !== JSON.stringify(chunkHashes) ||
            j.fileSha256 !== fileSha256) throw new Error(`META mismatch for ${receiver.id}`);
        receiver.chunkHashes = j.chunkHashes;
        for (let k = 0; k < indices.length; k++) {
          const f = await conn.recv(); expectType(f, T.CHUNK, 'CHUNK');
          const { index, payload } = parseChunkBody(f.body);
          if (!(await receiver.acceptChunk(index, payload))) {
            throw new Error(`${receiver.id} rejected seeded chunk ${index} (hash verify failed)`);
          }
        }
      })().then(() => done(), (e) => { handlerErr = e; done(); });
    });
    const sock = await connect(port);
    const conn = new FrameConn(sock);
    await conn.send(T.META, Buffer.from(meta));
    for (const i of indices) {
      const payload = src.data.subarray(i * CHUNK_SIZE, Math.min(fileSize, (i + 1) * CHUNK_SIZE));
      await conn.send(T.CHUNK, chunkBody(i, payload));
      counters.sourceBytesSent += payload.length;
      sentIndices.push(i);
    }
    conn.end();
    await doneP;
    await closeServer(server);
    if (handlerErr) throw handlerErr;
    console.log(`[seed] source->${label} chunks=${indices.join(',')} bytes=${indices.reduce((s, i) => s + Math.min(CHUNK_SIZE, fileSize - i * CHUNK_SIZE), 0)}`);
  }
  const evens = Array.from({ length: numChunks }, (_, i) => i).filter((i) => i % 2 === 0);
  const odds = Array.from({ length: numChunks }, (_, i) => i).filter((i) => i % 2 === 1);
  await seed(A, evens, 'A');
  await seed(B, odds, 'B');
  console.log(`bitmapA_after_seed=${A.bits()}`);
  console.log(`bitmapB_after_seed=${B.bits()}`);

  // Phase 2: A<->B direct loopback TCP. B connects to A; bitmaps exchanged,
  // then B fetches evens from A, then A fetches odds from B on same connection.
  // Failure drill: A corrupts chunk 0 payload once; B's per-chunk verify fails,
  // B does not mark the bit, retries, succeeds.
  const corruptOnce = new Set([0]);
  let aHandlerDone; const aHandlerP = new Promise((r) => { aHandlerDone = r; });
  let aHandlerErr = null;
  const { server: peerServer, port: peerPort } = await listen((socket) => {
    const conn = new FrameConn(socket);
    (async () => {
      const bf = await conn.recv(); expectType(bf, T.BITMAP, 'BITMAP from B');
      const bitsFromB = JSON.parse(bf.body.toString('utf8')).bits;
      await conn.send(T.BITMAP, Buffer.from(JSON.stringify({ from: 'A', bits: A.bits() })));
      // Serve B's requests.
      for (;;) {
        const f = await conn.recv();
        if (f.type === T.DONE) break;
        expectType(f, T.REQUEST, 'REQUEST or DONE');
        const idx = f.body.readUInt32BE(0);
        if (!A.bitmap[idx]) throw new Error(`A asked to serve chunk ${idx} it does not hold`);
        let payload = await A.readChunk(idx);
        if (corruptOnce.has(idx)) {
          corruptOnce.delete(idx);
          payload = Buffer.from(payload);
          payload[0] ^= 0xff; // simulated in-transit corruption, once only
        }
        await conn.send(T.CHUNK, chunkBody(idx, payload));
      }
      // A fetches its missing chunks from B.
      for (let idx = 0; idx < numChunks; idx++) {
        if (A.bitmap[idx] || bitsFromB[idx] !== '1') continue;
        for (let attempt = 1; attempt <= 3; attempt++) {
          await conn.send(T.REQUEST, idxBuf(idx));
          const f = await conn.recv(); expectType(f, T.CHUNK, 'CHUNK from B');
          const { index, payload } = parseChunkBody(f.body);
          if (await A.acceptChunk(index, payload)) { counters.peerBytesFetchedByA += payload.length; break; }
          counters.failedPeerChunkAttempts++;
          console.log(`[peer-drill] A fetch chunk ${index} attempt ${attempt}: ${HASH_NAME} mismatch — discarded, retrying`);
          if (attempt === 3) throw new Error(`A failed to fetch chunk ${idx} from B`);
        }
      }
      await conn.send(T.DONE, Buffer.from(JSON.stringify({ from: 'A', phase: 'peer-fetch-complete' })));
      conn.end();
    })().then(() => aHandlerDone(), (e) => { aHandlerErr = e; aHandlerDone(); });
  });

  const bSock = await connect(peerPort);
  const bConn = new FrameConn(bSock);
  await bConn.send(T.BITMAP, Buffer.from(JSON.stringify({ from: 'B', bits: B.bits() })));
  const af = await bConn.recv(); expectType(af, T.BITMAP, 'BITMAP from A');
  const bitsFromA = JSON.parse(af.body.toString('utf8')).bits;
  console.log(`[peer] A<->B bitmap exchange: A=${bitsFromA} B=${B.bits()}`);
  // B fetches missing evens from A (with one corrupt-then-retry drill on chunk 0).
  for (let idx = 0; idx < numChunks; idx++) {
    if (B.bitmap[idx] || bitsFromA[idx] !== '1') continue;
    for (let attempt = 1; attempt <= 3; attempt++) {
      console.log(`[peer] B requests chunk ${idx} from A (attempt ${attempt})`);
      await bConn.send(T.REQUEST, idxBuf(idx));
      const f = await bConn.recv(); expectType(f, T.CHUNK, 'CHUNK from A');
      const { index, payload } = parseChunkBody(f.body);
      counters.peerFetchAttemptsByB++; counters.peerWireBytesByB_inclFailedAttempt += payload.length;
      if (await B.acceptChunk(index, payload)) { counters.peerBytesFetchedByB += payload.length; break; }
      counters.failedPeerChunkAttempts++;
      console.log(`[peer-drill] B fetch chunk ${index} attempt ${attempt}: ${HASH_NAME} mismatch (simulated corruption) — not marking bitmap, retrying`);
      if (attempt === 3) throw new Error(`B failed to fetch chunk ${idx} from A`);
    }
  }
  console.log(`bitmapB_after_peer_fetch_from_A=${B.bits()}`);
  await bConn.send(T.DONE, Buffer.from(JSON.stringify({ from: 'B', phase: 'fetch-from-A-complete' })));
  // B now serves A's requests on the same connection.
  for (;;) {
    const f = await bConn.recv();
    if (f.type === T.DONE) break;
    expectType(f, T.REQUEST, 'REQUEST from A or DONE');
    const idx = f.body.readUInt32BE(0);
    if (!B.bitmap[idx]) throw new Error(`B asked to serve chunk ${idx} it does not hold`);
    await bConn.send(T.CHUNK, chunkBody(idx, await B.readChunk(idx)));
  }
  console.log('[peer] A fetched odds from B over the same A<->B connection');
  bConn.end();
  await aHandlerP;
  await closeServer(peerServer);
  if (aHandlerErr) throw aHandlerErr;

  await A.close(); await B.close();

  // Phase 3: whole-file verify.
  const shaA = await sha256File(A.outPath);
  const shaB = await sha256File(B.outPath);
  const matchA = shaA === fileSha256;
  const matchB = shaB === fileSha256;
  const uniqSent = new Set(sentIndices).size === sentIndices.length;
  if (!uniqSent || counters.sourceBytesSent !== fileSize || !matchA || !matchB) ok = false;
  console.log(`bitmapA_final=${A.bits()}`);
  console.log(`bitmapB_final=${B.bits()}`);
  console.log(`sha256Source=${fileSha256}`);
  console.log(`sha256A=${shaA}`);
  console.log(`sha256B=${shaB}`);
  console.log(`sourceBytesSent=${counters.sourceBytesSent}`);
  console.log(`peerBytesFetchedByA=${counters.peerBytesFetchedByA}`);
  console.log(`peerBytesFetchedByB=${counters.peerBytesFetchedByB}`);
  console.log(`peerFetchAttemptsByB=${counters.peerFetchAttemptsByB}`);
  console.log(`peerWireBytesByB_includingFailedAttempt=${counters.peerWireBytesByB_inclFailedAttempt}`);
  console.log(`failedPeerChunkAttempts=${counters.failedPeerChunkAttempts}`);
  console.log(`sourceSentEachChunkExactlyOnce=${uniqSent && counters.sourceBytesSent === fileSize}`);
  console.log(`finalSha256A_matches_source=${matchA}`);
  console.log(`finalSha256B_matches_source=${matchB}`);
  console.log(`wallTimeMs=${Math.round(performance.now() - t0)}`);
  console.log(ok ? 'RESULT: PASS' : 'RESULT: FAIL');
  if (!ok) process.exitCode = 1;
}

main().catch((e) => {
  console.error(`RESULT: FAIL (${e && e.stack ? e.stack : e})`);
  process.exitCode = 1;
});
