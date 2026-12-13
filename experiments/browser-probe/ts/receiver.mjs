// P4 browser-receiver SPIKE: role-A (host/receiver) client over the
// signaling relay tunnel — Node-runnable today, crypto code browser-portable.
//
// Mirrors, byte-for-byte, the Rust engine:
//   - core/transfer-core/src/crypto/pake.rs   (SPAKE2 + confirm + tunnel keys)
//   - core/transfer-core/src/tunnel.rs        (0x03 frames / 0x04 close)
//   - core/transfer-core/src/signaling.rs     (register / rooms / relay hello)
//   - core/transfer-core/src/transfer.rs      (run_pake order, serve_stream)
//   - core/transfer-core/src/protocol.rs      (manifest/chunk/ack wire types)
//   - core/transfer-core/src/store.rs         (v2 bitmap sidecar)
//   - server/signaling/src/main.rs            (register validation, room msgs)
//
// SPIKE ONLY identity: Ed25519 keypair derived from a FIXED seed
// (env PROBE_SEED_HEX, default 32 bytes of 0x42). Never use in production;
// a real browser receiver must use a persisted, per-device key.
//
// Crypto reuse: the SPAKE2/tunnel primitives below are duplicated from the
// sibling probe.mjs (which proves role B against the Rust engine) and
// adapted to role A. probe.mjs is intentionally NOT modified. All
// primitives are @noble/* only (no node:crypto); node:fs / node:path are
// used solely by the Node driver at the bottom (file output, argv, WS
// host) and are the seam to replace with File System Access in a browser.
//
// Usage:
//   node receiver.mjs --signaling <url> --room <32hex> --secret <32hex>
//                     --outdir <dir> [--alias X] [--timeout-ms N]

import { createReadStream } from 'node:fs';
import { mkdir, open, rename, rm, stat, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

import { chacha20poly1305 } from '@noble/ciphers/chacha.js';
import { ed25519 } from '@noble/curves/ed25519.js';
import { blake3 } from '@noble/hashes/blake3.js';
import { hkdf } from '@noble/hashes/hkdf.js';
import { hmac } from '@noble/hashes/hmac.js';
import { sha256 } from '@noble/hashes/sha2.js';
import { bytesToHex, concatBytes, hexToBytes, utf8ToBytes } from '@noble/hashes/utils.js';

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();

function log(...args) {
  console.log('[receiver]', ...args);
}

// ===========================================================================
// SPAKE2 role A + EasyTransfer confirmation/tunnel keys.
// Duplicated-adapted from probe.mjs (role B) — same noble primitives.
// Spec: crypto/pake.rs, spake2 0.4.0 Ed25519Group (docs/16-p4-browser-spike.md).
// ===========================================================================

const Point = ed25519.Point;

// L = 2^252 + 27742317777372353535851937790883648493 (Ed25519 group order).
export const L_ORDER = (1n << 252n) + 27742317777372353535851937790883648493n;
if (Point.Fn.ORDER !== L_ORDER) {
  throw new Error(`noble ed25519 group order mismatch: ${Point.Fn.ORDER} !== ${L_ORDER}`);
}

// spake2 crate Ed25519Group::const_m / const_n (compressed Edwards Y, LE).
const CONST_M_BYTES = hexToBytes('15cfd18e385952982b6a8f8c7854963b58e34388c8e6dae891db756481a02312');
const CONST_N_BYTES = hexToBytes('f04f2e7eb734b2a8f8b472eaf9c3c632576ac64aea650b496a8a20ff00e583c3');

export function modL(n) {
  const r = n % L_ORDER;
  return r >= 0n ? r : r + L_ORDER;
}

export function bytesToBigIntBE(bytes) {
  let n = 0n;
  for (const b of bytes) n = (n << 8n) | BigInt(b);
  return n;
}

export function bytesToBigIntLE(bytes) {
  let n = 0n;
  for (let i = bytes.length - 1; i >= 0; i--) n = (n << 8n) | BigInt(bytes[i]);
  return n;
}

// Noble v2 Point.multiply rejects scalars outside [1, L); dalek accepts 0
// and wide integers. Reduce mod L ourselves; map 0 to the identity.
export function scalarMult(point, scalar) {
  const s = modL(scalar);
  if (s === 0n) return Point.ZERO;
  return point.multiply(s);
}

function hkdfSha256(ikm, info, length) {
  // Empty salt == RustCrypto Hkdf::new(None, ..) byte-identically (probe.mjs).
  return hkdf(sha256, ikm, new Uint8Array(0), info, length);
}

// spake2 crate ed25519_hash_to_scalar: HKDF-SHA256(salt=b"", ikm=pw,
// info=b"SPAKE2 pw", len=48), big-endian integer of OKM mod L.
export function passwordScalar(password) {
  const okm = hkdfSha256(password, utf8ToBytes('SPAKE2 pw'), 48);
  return modL(bytesToBigIntBE(okm));
}

// Role-A scalar: fresh 64-byte wide reduction (dalek Scalar::random shape).
// Browser-portable RNG when available; deterministic HKDF fallback.
function randomScalarX(password, idA, idB) {
  for (let attempt = 0; attempt < 8; attempt++) {
    let wide;
    if (typeof globalThis.crypto?.getRandomValues === 'function') {
      wide = new Uint8Array(64);
      globalThis.crypto.getRandomValues(wide);
    } else {
      wide = hkdfSha256(
        concatBytes(password, idA, idB),
        utf8ToBytes('easytransfer-browser-receiver-spike-a-scalar'),
        64,
      );
    }
    const x = modL(bytesToBigIntLE(wide));
    if (x !== 0n) return x;
  }
  throw new Error('could not draw a non-zero SPAKE2 scalar');
}

/**
 * start_a: X = x*G + w*M; a_msg = 0x41 || compress(X)  (pake.rs:84-99).
 * Returns the state needed by finishRoleA plus the message bytes.
 */
export function startRoleA({ password, idA, idB, xInt }) {
  const w = passwordScalar(password);
  const x = modL(xInt);
  const constM = Point.fromBytes(CONST_M_BYTES);
  const xPoint = scalarMult(Point.BASE, x).add(scalarMult(constM, w));
  const xBytes = xPoint.toBytes();
  const aMsg = concatBytes(new Uint8Array([0x41]), xBytes);
  return { w, x, xBytes, aMsg, password, idA, idB };
}

/**
 * Role-A finish (mirror of probe.mjs computeRoleB, crossed):
 *   K_elem = x * (Y - w*N)
 *   K = SHA256(SHA256(pw)||SHA256(idA)||SHA256(idB)||X||Yraw||K_elem)
 *   th = SHA256(a_msg||b_msg); Kc_a/Kc_b/tag_a/tag_b; Kb = HKDF(...,64)
 *   Role A: own_tag=tag_a, peer_tag=tag_b, send=Kb[0..32], recv=Kb[32..64]
 * (crypto/pake.rs:134-192)
 */
export function finishRoleA(state, bMsg) {
  if (!(bMsg instanceof Uint8Array) || bMsg.length !== 33) {
    throw new Error(`b_msg must be 33 bytes (0x42 || 32-byte Y), got ${bMsg?.length} bytes`);
  }
  if (bMsg[0] !== 0x42) {
    throw new Error(`b_msg must start with 0x42 ('B'), got 0x${bMsg[0].toString(16)}`);
  }
  const constN = Point.fromBytes(CONST_N_BYTES);
  const yPoint = Point.fromBytes(bMsg.slice(1));
  const yBytes = bMsg.slice(1, 33); // raw received bytes, as in the crate
  const unblinded = yPoint.add(scalarMult(constN, modL(-state.w)));
  const kElemBytes = scalarMult(unblinded, state.x).toBytes();

  const K = sha256(
    concatBytes(
      sha256(state.password),
      sha256(state.idA),
      sha256(state.idB),
      state.xBytes,
      yBytes,
      kElemBytes,
    ),
  );

  const th = sha256(concatBytes(state.aMsg, bMsg)); // A message first, then B
  const kcA = hkdfSha256(K, concatBytes(utf8ToBytes('easytransfer-wan-v1-confirm-a'), th), 32);
  const kcB = hkdfSha256(K, concatBytes(utf8ToBytes('easytransfer-wan-v1-confirm-b'), th), 32);
  const tagA = hmac(sha256, kcA, concatBytes(utf8ToBytes('confirm-a'), th));
  const tagB = hmac(sha256, kcB, concatBytes(utf8ToBytes('confirm-b'), th));
  const kb = hkdfSha256(K, concatBytes(utf8ToBytes('easytransfer-wan-v1'), th), 64);

  return {
    K,
    th,
    kb,
    ownTag: tagA,
    peerTag: tagB,
    // Role A: send = Kb[0..32], recv = Kb[32..64] (pake.rs:170-177).
    sendKey: kb.slice(0, 32),
    recvKey: kb.slice(32, 64),
  };
}

function timingSafeEqualBytes(a, b) {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a[i] ^ b[i];
  return diff === 0;
}

// ===========================================================================
// Tunnel frames (core/transfer-core/src/tunnel.rs):
//   [0x03] || counter:u64be || ChaCha20Poly1305(key, nonce=0x00000000||counter, pt)
//   counter from 0 strictly in order per direction; close = [0x04];
//   plaintext <= 245760 bytes per frame.
// ===========================================================================

export const MAX_FRAME_PLAINTEXT = 245_760;
export const RELAY_HELLO = 0x00;
export const RELAY_PAKE = 0x01;
export const RELAY_CONFIRM = 0x02;
export const RELAY_FRAME = 0x03;
export const RELAY_CLOSE = 0x04;

export function nonceForCounter(counter) {
  const nonce = new Uint8Array(12);
  let c = BigInt(counter);
  for (let i = 0; i < 8; i++) {
    nonce[11 - i] = Number(c & 0xffn);
    c >>= 8n;
  }
  return nonce;
}

function u64beBytes(counter) {
  const out = new Uint8Array(8);
  let c = BigInt(counter);
  for (let i = 0; i < 8; i++) {
    out[7 - i] = Number(c & 0xffn);
    c >>= 8n;
  }
  return out;
}

export function encryptFrame(key, counter, plaintext) {
  const ciphertext = chacha20poly1305(key, nonceForCounter(counter)).encrypt(plaintext);
  return concatBytes(new Uint8Array([0x03]), u64beBytes(counter), ciphertext);
}

export function decryptFrame(key, frame, expectedCounter = 0n) {
  if (!(frame instanceof Uint8Array) || frame.length < 1 + 8 + 16) {
    throw new Error(`frame too short: ${frame?.length} bytes (need >= ${1 + 8 + 16})`);
  }
  if (frame[0] !== 0x03) {
    throw new Error(`bad frame type byte 0x${frame[0].toString(16)}, expected 0x03`);
  }
  const counter = bytesToBigIntBE(frame.slice(1, 9));
  if (counter !== BigInt(expectedCounter)) {
    throw new Error(`frame counter ${counter}, expected ${BigInt(expectedCounter)}`);
  }
  try {
    return chacha20poly1305(key, nonceForCounter(counter)).decrypt(frame.slice(9));
  } catch (e) {
    throw new Error(`ChaCha20-Poly1305 decrypt failed (counter ${counter}): ${e.message}`);
  }
}

// ===========================================================================
// Base64 (pure JS, browser-portable; no Buffer). Standard padded for
// register/relay; URL-safe no-pad for device_id (signaling.rs:70-77).
// ===========================================================================

const B64_STD = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
const B64_REVERSE = (() => {
  const m = new Map();
  for (let i = 0; i < B64_STD.length; i++) m.set(B64_STD[i], i);
  return m;
})();

export function b64EncodeStd(bytes) {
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

export function b64DecodeStd(text) {
  const clean = String(text).replace(/\s+/g, '');
  if (clean.length % 4 !== 0) {
    // Tolerate missing padding by re-padding (server always pads).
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

export function b64EncodeUrlNoPad(bytes) {
  return b64EncodeStd(bytes).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '');
}

// ===========================================================================
// Async FIFO queue with overall-deadline waits (signaling buffering).
// ===========================================================================

function timeoutError(label) {
  return new Error(`timeout waiting for ${label}`);
}

class AsyncQueue {
  constructor(name) {
    this.name = name;
    this.items = [];
    this.waiters = [];
    this.error = null;
    this.closed = false;
  }

  push(item) {
    if (this.closed) return;
    if (this.waiters.length > 0) {
      this.waiters.shift().resolve(item);
    } else {
      this.items.push(item);
    }
  }

  close(err) {
    if (this.closed) return;
    this.closed = true;
    if (err) this.error = err;
    const pending = this.waiters.splice(0);
    for (const w of pending) w.reject(this.error ?? new Error(`${this.name} closed`));
  }

  async pop(deadlineAt, label) {
    if (this.items.length > 0) return this.items.shift();
    if (this.error) throw this.error;
    if (this.closed) throw new Error(`${this.name} closed (EOF)`);
    const msLeft = deadlineAt === Infinity ? Infinity : deadlineAt - Date.now();
    if (msLeft <= 0) throw timeoutError(label ?? this.name);
    return new Promise((resolve, reject) => {
      const waiter = {
        resolve: (v) => {
          if (waiter.timer) clearTimeout(waiter.timer);
          resolve(v);
        },
        reject: (e) => {
          if (waiter.timer) clearTimeout(waiter.timer);
          reject(e);
        },
        timer: null,
      };
      if (msLeft !== Infinity) {
        waiter.timer = setTimeout(() => {
          const idx = this.waiters.indexOf(waiter);
          if (idx >= 0) this.waiters.splice(idx, 1);
          reject(timeoutError(label ?? this.name));
        }, msLeft);
      }
      this.waiters.push(waiter);
    });
  }
}

// ===========================================================================
// Signaling client (mirror of core/transfer-core/src/signaling.rs).
// ALL relay payloads are buffered FIFO from the moment the socket opens;
// control messages are queued separately in arrival order.
// ===========================================================================

class SignalingClient {
  constructor(ws, ownDeviceId) {
    this.ws = ws;
    this.ownDeviceId = ownDeviceId;
    this.roomIdHex = null;
    this.peerDeviceId = null;
    this.relayQueue = new AsyncQueue('relay payload');
    this.controlQueue = new AsyncQueue('signaling control message');
    this.closedError = null;
  }

  static async connect(signalingUrl, { deviceId, pubkeyBytes, alias, signMessage }, deadlineAt) {
    const ws = new WebSocket(signalingUrl);
    const client = new SignalingClient(ws, deviceId);

    const fail = (err) => {
      if (!client.closedError) client.closedError = err;
      client.relayQueue.close(err);
      client.controlQueue.close(err);
    };

    ws.addEventListener('message', (event) => {
      try {
        client.onMessage(event.data);
      } catch (e) {
        log('signaling message handling error:', e.message);
      }
    });
    ws.addEventListener('error', () => {
      fail(new Error(`signaling websocket error (${signalingUrl})`));
    });
    ws.addEventListener('close', () => {
      fail(new Error('signaling connection closed by server'));
    });

    await new Promise((resolve, reject) => {
      const msLeft = deadlineAt === Infinity ? Infinity : deadlineAt - Date.now();
      if (msLeft <= 0) {
        reject(timeoutError(`signaling websocket open (${signalingUrl})`));
        return;
      }
      const timer =
        msLeft === Infinity
          ? null
          : setTimeout(() => {
              cleanup();
              reject(timeoutError(`signaling websocket open (${signalingUrl})`));
            }, msLeft);
      const onOpen = () => {
        cleanup();
        resolve();
      };
      const onErr = () => {
        cleanup();
        reject(new Error(`connecting to signaling ${signalingUrl}`));
      };
      const cleanup = () => {
        if (timer) clearTimeout(timer);
        ws.removeEventListener('open', onOpen);
        ws.removeEventListener('error', onErr);
      };
      ws.addEventListener('open', onOpen);
      ws.addEventListener('error', onErr);
    });

    const challenge = await client.waitForType('challenge', deadlineAt);
    const nonceRaw = challenge.nonce;
    if (nonceRaw === undefined || nonceRaw === null) {
      throw new Error('signaling challenge missing nonce');
    }
    const nonce = typeof nonceRaw === 'string' ? nonceRaw : String(nonceRaw);
    const ts = Math.floor(Date.now() / 1000);
    const sigMsg = `${nonce}|${deviceId}|${alias}|${ts}`;
    const sig = signMessage(textEncoder.encode(sigMsg));
    client.sendJson({
      type: 'register',
      device_id: deviceId,
      pubkey: b64EncodeStd(pubkeyBytes),
      alias,
      device_type: 'browser',
      version: '1.0',
      caps: ['wan-tunnel'],
      ts,
      sig: b64EncodeStd(sig),
    });
    const registered = await client.waitForType('registered', deadlineAt);
    log('registered', JSON.stringify(registered));
    return client;
  }

  onMessage(data) {
    let text;
    if (typeof data === 'string') {
      text = data;
    } else if (data instanceof ArrayBuffer) {
      text = textDecoder.decode(new Uint8Array(data));
    } else if (ArrayBuffer.isView(data)) {
      text = textDecoder.decode(data);
    } else {
      text = String(data);
    }
    let msg;
    try {
      msg = JSON.parse(text);
    } catch {
      log('ignoring non-JSON signaling message');
      return;
    }
    if (!msg || typeof msg !== 'object') return;
    this.capturePeer(msg);
    const type = typeof msg.type === 'string' ? msg.type : '';
    if (type === 'relay') {
      if (typeof msg.data !== 'string') {
        throw new Error('signaling relay missing string data');
      }
      let payload;
      try {
        payload = b64DecodeStd(msg.data.trim());
      } catch (e) {
        throw new Error(`signaling relay data is not standard base64: ${e.message}`);
      }
      this.relayQueue.push(payload);
      return;
    }
    if (type === 'room-peer-left') {
      // Mirror signaling.rs pump: feed the tunnel-close sentinel so
      // reads EOF instead of hanging (also surfaces during PAKE waits).
      this.relayQueue.push(new Uint8Array([RELAY_CLOSE]));
    }
    this.controlQueue.push(msg);
  }

  // Mirror signaling.rs capture_peer (449-475): first candidate that is
  // non-empty and not our own id wins.
  capturePeer(v) {
    const candidates = [];
    for (const field of ['peer_device_id', 'from', 'device_id', 'sender_device_id', 'peer_id']) {
      if (typeof v[field] === 'string') candidates.push(v[field]);
    }
    if (v.peer && typeof v.peer === 'object') {
      for (const field of ['device_id', 'id', 'peer_device_id']) {
        if (typeof v.peer[field] === 'string') candidates.push(v.peer[field]);
      }
    }
    for (const c of candidates) {
      if (c.length > 0 && c !== this.ownDeviceId) {
        this.peerDeviceId = c;
        return;
      }
    }
  }

  notePeerDeviceId(deviceId) {
    if (deviceId && deviceId !== this.ownDeviceId) {
      this.peerDeviceId = deviceId;
    }
  }

  sendJson(v) {
    if (this.ws.readyState !== WebSocket.OPEN) {
      throw new Error('signaling websocket is not open');
    }
    this.ws.send(JSON.stringify(v));
  }

  async waitForType(type, deadlineAt) {
    for (;;) {
      const v = await this.controlQueue.pop(deadlineAt, `signaling message '${type}'`);
      this.capturePeer(v);
      const t = typeof v.type === 'string' ? v.type : '';
      if (t === type) return v;
      if (t === 'error') {
        const code = v.code !== undefined ? JSON.stringify(v.code) : 'unknown';
        const message =
          typeof v.message === 'string'
            ? v.message
            : typeof v.error === 'string'
              ? v.error
              : 'signaling error';
        throw new Error(`signaling error ${code}: ${message}`);
      }
      log(`skipping signaling message type=${t || '(none)'} while waiting for '${type}'`);
    }
  }

  async sendRelayPayload(payload) {
    if (!this.roomIdHex) throw new Error('signaling relay before room entry');
    this.sendJson({ type: 'relay', room_id: this.roomIdHex, data: b64EncodeStd(payload) });
  }

  async recvRelayPayload(deadlineAt, label) {
    return this.relayQueue.pop(deadlineAt, label ?? 'relay payload');
  }

  close() {
    try {
      this.ws.close();
    } catch {
      /* already closing */
    }
    const err = this.closedError ?? new Error('signaling connection closed');
    this.relayQueue.close(err);
    this.controlQueue.close(err);
  }
}

// ===========================================================================
// Tunnel plaintext stream over the relay queue (tunnel.rs semantics).
// ===========================================================================

class TunnelReader {
  constructor(client, recvKey, deadlineAt) {
    this.client = client;
    this.recvKey = recvKey;
    this.deadlineAt = deadlineAt;
    this.chunks = []; // plaintext Uint8Arrays, FIFO
    this.headOffset = 0; // consumed bytes in chunks[0]
    this.buffered = 0;
    this.eof = false;
    this.recvExpected = 0n;
  }

  async fillOne() {
    if (this.eof) return false;
    const payload = await this.client.recvRelayPayload(this.deadlineAt, 'tunnel frame');
    if (payload.length === 0) {
      throw new Error('unexpected relay payload in tunnel: first byte undefined (empty payload)');
    }
    const first = payload[0];
    if (first === RELAY_CLOSE) {
      this.eof = true;
      return false;
    }
    if (first !== RELAY_FRAME) {
      throw new Error(
        `unexpected relay payload in tunnel: first byte 0x${first.toString(16)}`,
      );
    }
    const plaintext = decryptFrame(this.recvKey, payload, this.recvExpected);
    this.recvExpected += 1n;
    if (plaintext.length > 0) {
      this.chunks.push(plaintext);
      this.buffered += plaintext.length;
    }
    return true;
  }

  async readExact(n) {
    if (!Number.isSafeInteger(n) || n < 0) throw new Error(`invalid readExact length ${n}`);
    const out = new Uint8Array(n);
    let filled = 0;
    while (filled < n) {
      if (this.buffered > 0) {
        const head = this.chunks[0];
        const avail = head.length - this.headOffset;
        const take = Math.min(avail, n - filled);
        out.set(head.subarray(this.headOffset, this.headOffset + take), filled);
        filled += take;
        this.headOffset += take;
        this.buffered -= take;
        if (this.headOffset === head.length) {
          this.chunks.shift();
          this.headOffset = 0;
        }
      } else {
        const progressed = await this.fillOne();
        if (!progressed && this.buffered === 0) break;
      }
    }
    if (filled < n) {
      throw new Error(`unexpected EOF reading plaintext stream: wanted ${n}, got ${filled}`);
    }
    return out;
  }

  async readMsg() {
    const lenBytes = await this.readExact(8);
    const lenBig = new DataView(lenBytes.buffer, lenBytes.byteOffset, 8).getBigUint64(0, false);
    if (lenBig > 64n * 1024n * 1024n) {
      throw new Error(`message too large: ${lenBig}`);
    }
    const len = Number(lenBig);
    return this.readExact(len);
  }
}

class TunnelWriter {
  constructor(client, sendKey) {
    this.client = client;
    this.sendKey = sendKey;
    this.sendCounter = 0n;
  }

  async writePlaintext(bytes) {
    if (bytes.length === 0) return;
    for (let off = 0; off < bytes.length; off += MAX_FRAME_PLAINTEXT) {
      const slice = bytes.subarray(off, Math.min(off + MAX_FRAME_PLAINTEXT, bytes.length));
      if (slice.length > MAX_FRAME_PLAINTEXT) throw new Error('frame plaintext too large');
      const frame = encryptFrame(this.sendKey, this.sendCounter, slice);
      this.sendCounter += 1n;
      await this.client.sendRelayPayload(frame);
    }
  }

  async writeMsg(value) {
    const json = textEncoder.encode(JSON.stringify(value));
    const framed = concatBytes(u64beBytes(json.length), json);
    await this.writePlaintext(framed);
  }
}

// ===========================================================================
// PAKE exchange driver (mirror transfer.rs run_pake, role A only).
// ===========================================================================

async function recvRelayClassified(client, want, what, deadlineAt) {
  for (;;) {
    const payload = await client.recvRelayPayload(deadlineAt, `relay payload during ${what}`);
    if (payload.length === 0) throw new Error(`empty relay payload during ${what}`);
    const first = payload[0];
    if (first === want) return payload;
    if (first === RELAY_HELLO) {
      // Pre-PAKE device-id announcement; peer id captured by client too.
      try {
        client.notePeerDeviceId(textDecoder.decode(payload.slice(1)));
      } catch {
        /* ignore undecodable hello body */
      }
      continue;
    }
    throw new Error(
      `unexpected relay payload during ${what}: first byte 0x${first.toString(16)} (expected 0x${want.toString(16)})`,
    );
  }
}

async function runPakeRoleA(client, secret, ownDeviceId, deadlineAt) {
  const idA = textEncoder.encode(ownDeviceId);

  const start = (peerDeviceId) => {
    const idB = textEncoder.encode(peerDeviceId);
    const xInt = randomScalarX(secret, idA, idB);
    return startRoleA({ password: secret, idA, idB, xInt });
  };

  let bufferedPeerPake = null;
  let state;
  if (client.peerDeviceId) {
    state = start(client.peerDeviceId);
    log(`pake start (role A), peer=${client.peerDeviceId}`);
  } else {
    // 0x00 hello fallback (transfer.rs:902-923): announce our id, then
    // learn the peer's from its hello or its PAKE message's `from`.
    const hello = concatBytes(new Uint8Array([RELAY_HELLO]), textEncoder.encode(ownDeviceId));
    await client.sendRelayPayload(hello);
    log('pake: sent 0x00 hello, awaiting peer device_id');
    while (!client.peerDeviceId) {
      const payload = await client.recvRelayPayload(deadlineAt, 'peer device_id during pake exchange');
      if (payload.length === 0) throw new Error('empty relay payload during pake exchange');
      const first = payload[0];
      if (first === RELAY_HELLO) {
        client.notePeerDeviceId(textDecoder.decode(payload.slice(1)));
      } else if (first === RELAY_PAKE) {
        bufferedPeerPake = payload;
        break;
      } else {
        throw new Error(
          `unexpected relay payload during pake exchange: first byte 0x${first.toString(16)}`,
        );
      }
    }
    if (!client.peerDeviceId) {
      throw new Error('peer device_id unknown from signaling (room or relay)');
    }
    state = start(client.peerDeviceId);
    log(`pake start (role A, hello fallback), peer=${client.peerDeviceId}`);
  }

  await client.sendRelayPayload(concatBytes(new Uint8Array([RELAY_PAKE]), state.aMsg));
  log('pake: sent PAKE msg (0x01)');

  const peerPayload =
    bufferedPeerPake ??
    (await recvRelayClassified(client, RELAY_PAKE, 'pake exchange', deadlineAt));
  log('pake: received peer PAKE msg, finishing');
  const keys = finishRoleA(state, peerPayload.slice(1));

  // Both sides send their tag first, then verify the peer's (transfer.rs:951-963).
  await client.sendRelayPayload(concatBytes(new Uint8Array([RELAY_CONFIRM]), keys.ownTag));
  log('pake: sent confirm tag (0x02), awaiting peer tag');
  const peerTagPayload = await recvRelayClassified(client, RELAY_CONFIRM, 'pake confirmation', deadlineAt);
  const peerTag = peerTagPayload.slice(1);
  if (peerTag.length !== 32 || !timingSafeEqualBytes(peerTag, keys.peerTag)) {
    throw new Error('pake confirmation failed');
  }
  log('pake: confirmation verified');
  return keys;
}

// ===========================================================================
// Bitmap sidecar (store.rs v2): header JSON line + packed LSB-first bits.
//   {"v":2,"transfer_id":"...","size":N,"chunk_hashes_sha256":"<hex>"}\n<bits>
// chunk_hashes_sha256 = hex(SHA256(chunk_hashes.join(",")))  (store.rs:38-40)
// ===========================================================================

function chunkHashesSha256Hex(chunkHashes) {
  return bytesToHex(sha256(textEncoder.encode(chunkHashes.join(','))));
}

class Bitmap {
  constructor(nChunks, transferId, size, chunkHashes) {
    this.n = nChunks;
    this.transferId = transferId;
    this.size = size;
    this.chunkHashesSha256 = chunkHashesSha256Hex(chunkHashes);
    this.bits = new Uint8Array(Math.ceil(nChunks / 8));
  }

  get(i) {
    if (i >= this.n) return false;
    return (this.bits[i >> 3] & (1 << (i % 8))) !== 0;
  }

  set(i) {
    if (i < this.n) this.bits[i >> 3] |= 1 << (i % 8);
  }

  countSet() {
    let c = 0;
    for (let i = 0; i < this.n; i++) if (this.get(i)) c++;
    return c;
  }

  toHex() {
    return bytesToHex(this.bits);
  }

  async save(filePath) {
    const header = JSON.stringify({
      v: 2,
      transfer_id: this.transferId,
      size: this.size,
      chunk_hashes_sha256: this.chunkHashesSha256,
    });
    const bytes = concatBytes(textEncoder.encode(`${header}\n`), this.bits);
    await writeFile(filePath, bytes);
  }

  // Mirror store.rs Bitmap::load (144-175): returns {bitmap, valid};
  // any mismatch/missing/corrupt sidecar yields a fresh bound bitmap.
  // The chunk count here follows store.rs (chunk_hashes.length); the
  // serve loop re-sizes bits to chunk_count(size, chunk_size) as needed
  // (identical whenever the sender's hashes match its manifest size).
  static async load(filePath, transferId, size, chunkHashes) {
    const fresh = () => new Bitmap(chunkHashes.length, transferId, size, chunkHashes);
    let raw;
    try {
      raw = await readAllBytes(filePath);
    } catch {
      return { bitmap: fresh(), valid: false };
    }
    const newline = raw.indexOf(0x0a);
    if (newline < 0) return { bitmap: fresh(), valid: false };
    let header;
    try {
      header = JSON.parse(textDecoder.decode(raw.subarray(0, newline)));
    } catch {
      return { bitmap: fresh(), valid: false };
    }
    if (
      !header ||
      header.v !== 2 ||
      header.transfer_id !== transferId ||
      header.size !== size ||
      header.chunk_hashes_sha256 !== chunkHashesSha256Hex(chunkHashes)
    ) {
      return { bitmap: fresh(), valid: false };
    }
    const bm = fresh();
    const payload = raw.subarray(newline + 1);
    bm.bits = new Uint8Array(Math.ceil(chunkHashes.length / 8));
    bm.bits.set(payload.subarray(0, bm.bits.length));
    return { bitmap: bm, valid: true };
  }

  // Re-size to a serve-loop chunk count (truncate/pad), preserving bits.
  resizeTo(nChunks) {
    if (this.n === nChunks) return;
    const bits = new Uint8Array(Math.ceil(nChunks / 8));
    bits.set(this.bits.subarray(0, bits.length));
    this.bits = bits;
    this.n = nChunks;
  }
}

async function readAllBytes(filePath) {
  const chunks = [];
  for await (const chunk of createReadStream(filePath)) {
    chunks.push(new Uint8Array(chunk));
  }
  return concatBytes(...chunks);
}

// ===========================================================================
// Path helpers (mirror transfer.rs safe_relative + with_extension naming).
// ===========================================================================

// Rust safe_relative (transfer.rs:215-224): only Normal/CurDir components
// allowed; ParentDir/RootDir/Prefix are rejected. Split on both separators
// (Windows sender paths) and drop empty/"." segments.
function safeRelativeSegments(p) {
  if (typeof p !== 'string' || p.length === 0 || p.includes('\0')) {
    throw new Error(`unsafe path in manifest: ${p}`);
  }
  if (/^[A-Za-z]:/.test(p) || p.startsWith('/') || p.startsWith('\\')) {
    throw new Error(`unsafe path in manifest: ${p}`);
  }
  const segments = p.split(/[\\/]+/).filter((s) => s.length > 0 && s !== '.');
  if (segments.length === 0 || segments.some((s) => s === '..')) {
    throw new Error(`unsafe path in manifest: ${p}`);
  }
  return segments;
}

// Rust Path::with_extension on the file name only (transfer.rs:337-342):
// replace the extension after the last dot (a leading dot is part of the
// stem, e.g. ".hidden" -> ".hidden.et-partial").
function withExtension(fullPath, ext) {
  const dir = path.dirname(fullPath);
  const base = path.basename(fullPath);
  const dot = base.lastIndexOf('.');
  const stem = dot > 0 ? base.slice(0, dot) : base;
  return path.join(dir, `${stem}.${ext}`);
}

function chunkCount(size, chunkSize) {
  return size === 0 ? 0 : Math.ceil(size / chunkSize);
}

function chunkLen(size, chunkSize, index) {
  const start = index * chunkSize;
  if (start >= size) return 0;
  return Math.min(size - start, chunkSize);
}

async function pathExists(p) {
  try {
    await stat(p);
    return true;
  } catch {
    return false;
  }
}

// Streaming whole-file BLAKE3 (mirror hash.rs hash_file, 1 MiB buffer).
async function hashFileBlake3Hex(filePath) {
  const hasher = blake3.create();
  const buf = new Uint8Array(1024 * 1024);
  const handle = await open(filePath, 'r');
  try {
    for (;;) {
      const { bytesRead } = await handle.read(buf, 0, buf.length, null);
      if (bytesRead === 0) break;
      hasher.update(buf.subarray(0, bytesRead));
    }
  } finally {
    await handle.close();
  }
  return bytesToHex(hasher.digest());
}

async function writeAllAt(handle, buf, fileOffset) {
  let written = 0;
  while (written < buf.length) {
    const { bytesWritten } = await handle.write(buf, written, buf.length - written, fileOffset + written);
    if (bytesWritten <= 0) throw new Error('short write to partial file');
    written += bytesWritten;
  }
}

// ===========================================================================
// File protocol over the tunnel plaintext (mirror transfer.rs serve_stream
// lines 271-491 exactly): manifest -> PrepareResponse -> chunk loop ->
// __FINISH__ -> whole-file verify -> rename -> Ack{ok:true,message:"complete"}.
// ===========================================================================

const FINISH_ID = '__FINISH__';

function requireSafeNonNegativeInt(value, label) {
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new Error(`${label} must be a non-negative integer, got ${value}`);
  }
  return value;
}

async function serveStream(reader, writer, outdir) {
  const manifestBytes = await reader.readMsg();
  let manifest;
  try {
    manifest = JSON.parse(textDecoder.decode(manifestBytes));
  } catch (e) {
    throw new Error(`invalid manifest JSON: ${e.message}`);
  }
  if (!manifest || typeof manifest !== 'object') throw new Error('invalid manifest');
  if (typeof manifest.transfer_id !== 'string') throw new Error('manifest missing transfer_id');
  requireSafeNonNegativeInt(manifest.chunk_size, 'manifest.chunk_size');
  if (!(manifest.chunk_size > 0)) throw new Error('chunk_size must be > 0');
  if (!Array.isArray(manifest.files)) throw new Error('manifest missing files array');
  for (const entry of manifest.files) {
    if (!entry || typeof entry !== 'object') throw new Error('invalid manifest file entry');
    if (typeof entry.id !== 'string' || typeof entry.path !== 'string') {
      throw new Error('manifest file entry missing id/path');
    }
    requireSafeNonNegativeInt(entry.size, `manifest size for ${entry.path}`);
    if (typeof entry.blake3 !== 'string') throw new Error(`manifest missing blake3 for ${entry.path}`);
    if (!Array.isArray(entry.chunk_hashes) || !entry.chunk_hashes.every((h) => typeof h === 'string')) {
      throw new Error(`manifest chunk_hashes for ${entry.path} must be a string array`);
    }
  }

  const senderAlias = typeof manifest.sender_alias === 'string' ? manifest.sender_alias : '';
  log(
    `manifest transfer_id=${manifest.transfer_id} chunk_size=${manifest.chunk_size} ` +
      `sender_alias=${JSON.stringify(senderAlias)} files=${manifest.files.length}`,
  );
  for (const f of manifest.files) {
    log(`  incoming file path=${f.path} size=${f.size} chunks=${f.chunk_hashes.length}`);
  }
  // Auto-accept (spike): the Rust prepare gate default (None callback).
  log('auto-accepting transfer (spike)');

  const partials = new Map(); // file_id -> {entry, partialPath, bitmapPath, bitmap, handle, finalPath}
  const bitmaps = {};
  const openHandles = [];

  try {
    for (const entry of manifest.files) {
      const relative = safeRelativeSegments(entry.path);
      const finalPath = path.join(outdir, ...relative);
      await mkdir(path.dirname(finalPath), { recursive: true });

      // Stable naming (transfer.rs:337-342): with_extension chain.
      const partialPath = withExtension(finalPath, 'et-partial');
      const bitmapPath = withExtension(partialPath, 'et-bitmap');

      const n = chunkCount(entry.size, manifest.chunk_size);
      let bitmap;
      if ((await pathExists(bitmapPath)) && (await pathExists(partialPath))) {
        const loaded = await Bitmap.load(bitmapPath, manifest.transfer_id, entry.size, entry.chunk_hashes);
        bitmap = loaded.bitmap;
        bitmap.resizeTo(n);
        log(`resume: file=${entry.id} sidecar_valid=${loaded.valid} chunks_present=${bitmap.countSet()}/${n}`);
      } else {
        bitmap = new Bitmap(n, manifest.transfer_id, entry.size, entry.chunk_hashes);
      }

      // Preallocate partial to full size: set_len(entry.size) (transfer.rs:367).
      if (!(await pathExists(partialPath))) {
        await writeFile(partialPath, new Uint8Array(0));
      }
      const handle = await open(partialPath, 'r+');
      openHandles.push(handle);
      await handle.truncate(entry.size);

      bitmaps[entry.id] = bitmap.toHex();
      partials.set(entry.id, { entry, partialPath, bitmapPath, bitmap, handle, finalPath });
    }

    await writer.writeMsg({
      session_id: manifest.transfer_id,
      bitmaps,
      accept: true,
    });
    log('sent PrepareResponse accept=true');

    let chunksDone = 0;
    for (;;) {
      const hdrBytes = await reader.readMsg();
      let hdr;
      try {
        hdr = JSON.parse(textDecoder.decode(hdrBytes));
      } catch (e) {
        throw new Error(`invalid ChunkHeader JSON: ${e.message}`);
      }
      if (!hdr || typeof hdr !== 'object' || typeof hdr.file_id !== 'string') {
        throw new Error('invalid ChunkHeader: missing file_id');
      }
      if (hdr.file_id === FINISH_ID) break;

      requireSafeNonNegativeInt(hdr.index, 'chunk index');
      requireSafeNonNegativeInt(hdr.len, 'chunk len');
      if (typeof hdr.hash !== 'string') throw new Error('ChunkHeader missing hash');

      const partial = partials.get(hdr.file_id);
      if (!partial) throw new Error(`unknown file id ${hdr.file_id}`);

      // Rust sets the bit before reading (transfer.rs:422) but persists
      // the sidecar only after verify+write (445); mirror that order.
      partial.bitmap.set(hdr.index);

      const payload = await reader.readExact(hdr.len);
      const got = bytesToHex(blake3(payload));
      if (got !== hdr.hash) {
        throw new Error(`chunk ${hdr.index} hash mismatch`);
      }

      const offset = hdr.index * manifest.chunk_size;
      await writeAllAt(partial.handle, payload, offset);
      await partial.handle.sync();
      await partial.bitmap.save(partial.bitmapPath);

      chunksDone += 1;
      log(`chunk file=${hdr.file_id} index=${hdr.index} len=${hdr.len} verified+written (${chunksDone} chunks)`);
    }

    // Close handles before verify/rename (Windows cannot rename open files).
    for (const h of openHandles.splice(0)) {
      await h.close().catch(() => {});
    }

    // Verify whole files, then rename partial -> final (transfer.rs:468-480).
    for (const entry of manifest.files) {
      const partial = partials.get(entry.id);
      const whole = await hashFileBlake3Hex(partial.partialPath);
      if (whole !== entry.blake3) {
        throw new Error(`whole-file hash mismatch for ${entry.path}`);
      }
      await rename(partial.partialPath, partial.finalPath);
      await rm(partial.bitmapPath, { force: true }).catch(() => {});
      log(`complete file=${entry.path} size=${entry.size} -> ${partial.finalPath}`);
    }
  } finally {
    for (const h of openHandles.splice(0)) {
      await h.close().catch(() => {});
    }
  }

  await writer.writeMsg({ ok: true, message: 'complete' });
  log('sent Ack ok=true message=complete');
}

// ===========================================================================
// Node driver: identity, CLI, wiring. (Browser seam: fs/argv/WebSocket host.)
// ===========================================================================

const USAGE = `usage: node receiver.mjs --signaling <url> --room <32hex> --secret <32hex> --outdir <dir> [--alias X] [--timeout-ms N]
  --signaling   signaling WebSocket URL (default ws://127.0.0.1:18787/v1/ws)
  --room        room id hex (required, 32 hex chars = 16 bytes)
  --secret      pairing secret hex (required, 32 hex chars = 16 bytes; hex-decoded to PAKE password bytes)
  --outdir      directory for received files (required)
  --alias       device alias (default "BrowserReceiver")
  --timeout-ms  overall deadline in ms (default 600000; 0 = no deadline)
  env PROBE_SEED_HEX  Ed25519 seed hex, 32 bytes (SPIKE ONLY; default 32 bytes of 0x42)`;

function parseArgs(argv) {
  const opts = {
    signaling: 'ws://127.0.0.1:18787/v1/ws',
    alias: 'BrowserReceiver',
    timeoutMs: 600_000,
  };
  const args = argv.slice(2);
  for (let i = 0; i < args.length; i++) {
    const flag = args[i];
    if (flag === '--help' || flag === '-h') return { help: true };
    const value = () => {
      if (i + 1 >= args.length) throw new Error(`${flag} requires a value`);
      return args[++i];
    };
    switch (flag) {
      case '--signaling':
        opts.signaling = value();
        break;
      case '--room':
        opts.room = value();
        break;
      case '--secret':
        opts.secret = value();
        break;
      case '--outdir':
        opts.outdir = value();
        break;
      case '--alias':
        opts.alias = value();
        break;
      case '--timeout-ms': {
        const raw = value();
        if (!/^\d+$/.test(raw)) throw new Error(`--timeout-ms must be a non-negative integer, got ${JSON.stringify(raw)}`);
        opts.timeoutMs = Number(raw);
        break;
      }
      default:
        throw new Error(`unknown argument ${JSON.stringify(flag)}`);
    }
  }
  if (!opts.room) throw new Error('missing required --room');
  if (!opts.secret) throw new Error('missing required --secret');
  if (!opts.outdir) throw new Error('missing required --outdir');
  if (!/^[0-9a-fA-F]{32}$/.test(opts.room)) {
    throw new Error(`--room must be 32 hex chars (16 bytes), got ${JSON.stringify(opts.room)}`);
  }
  opts.room = opts.room.toLowerCase();
  if (!/^[0-9a-fA-F]+$/.test(opts.secret) || opts.secret.length % 2 !== 0) {
    throw new Error('--secret must be even-length hex');
  }
  opts.secretBytes = hexToBytes(opts.secret);
  if (opts.secretBytes.length === 0) throw new Error('--secret must be non-empty hex');
  return opts;
}

function spikeSeedBytes() {
  const raw = process.env.PROBE_SEED_HEX;
  if (raw === undefined) return new Uint8Array(32).fill(0x42); // SPIKE ONLY
  const trimmed = raw.trim();
  if (!/^[0-9a-fA-F]+$/.test(trimmed) || trimmed.length % 2 !== 0) {
    throw new Error('PROBE_SEED_HEX must be even-length hex (SPIKE ONLY)');
  }
  const seed = hexToBytes(trimmed);
  if (seed.length !== 32) {
    throw new Error(`PROBE_SEED_HEX must decode to 32 bytes, got ${seed.length} (SPIKE ONLY)`);
  }
  return seed;
}

async function main(argv) {
  let opts;
  try {
    opts = parseArgs(argv);
  } catch (e) {
    console.error(USAGE);
    console.error(`error: ${e.message}`);
    return 2;
  }
  if (opts.help) {
    console.log(USAGE);
    return 0;
  }

  const deadlineAt = opts.timeoutMs > 0 ? Date.now() + opts.timeoutMs : Infinity;

  let seed;
  try {
    seed = spikeSeedBytes();
  } catch (e) {
    console.error(USAGE);
    console.error(`error: ${e.message}`);
    return 2;
  }
  const pubkeyBytes = ed25519.getPublicKey(seed);
  const deviceId = b64EncodeUrlNoPad(sha256(pubkeyBytes));
  log(`identity device_id=${deviceId} alias=${opts.alias} pubkey=${bytesToHex(pubkeyBytes)}`);

  await mkdir(opts.outdir, { recursive: true });

  const client = await SignalingClient.connect(opts.signaling, {
    deviceId,
    pubkeyBytes,
    alias: opts.alias,
    signMessage: (msg) => ed25519.sign(msg, seed),
  }, deadlineAt);

  try {
    client.roomIdHex = opts.room;
    client.sendJson({ type: 'create-room', room_id: opts.room });
    const created = await client.waitForType('room-created', deadlineAt);
    log(`room-created room_id=${created.room_id ?? opts.room}`);

    // READY is flushed BEFORE the peer joins so the launcher can start
    // the Rust sender, whose join-room then produces room-peer-joined.
    console.log(`READY ${deviceId} ${opts.room}`);

    const joined = await client.waitForType('room-peer-joined', deadlineAt);
    log(
      `room-peer-joined peer_device_id=${client.peerDeviceId ?? joined.peer_device_id ?? '(unknown)'}`,
    );

    const keys = await runPakeRoleA(client, opts.secretBytes, deviceId, deadlineAt);
    log(`pake complete send_key=${bytesToHex(keys.sendKey)} recv_key=${bytesToHex(keys.recvKey)}`);

    const reader = new TunnelReader(client, keys.recvKey, deadlineAt);
    const writer = new TunnelWriter(client, keys.sendKey);
    await serveStream(reader, writer, opts.outdir);

    log('transfer complete');
    return 0;
  } finally {
    client.close();
  }
}

const isMain =
  typeof process !== 'undefined' &&
  Array.isArray(process.argv) &&
  typeof process.argv[1] === 'string' &&
  import.meta.url === pathToFileURL(process.argv[1]).href;

if (isMain) {
  main(process.argv)
    .then((code) => {
      process.exitCode = code;
    })
    .catch((err) => {
      console.error(`[receiver] error: ${err?.stack ?? err}`);
      process.exitCode = 1;
    });
}
