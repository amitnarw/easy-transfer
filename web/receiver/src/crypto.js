// SPAKE2 role A + EasyTransfer confirmation/tunnel keys + tunnel frames.
// Ported faithfully from experiments/browser-probe/ts/receiver.mjs (role A),
// which mirrors, byte-for-byte: crypto/pake.rs, tunnel.rs, signaling.rs
// (base64), transfer.rs (run_pake order). Spec: docs/16-p4-browser-spike.md.
// Browser-only: @noble/* primitives + Web Crypto RNG; no Node built-ins.

import { chacha20poly1305 } from '@noble/ciphers/chacha.js';
import { ed25519 } from '@noble/curves/ed25519.js';
import { hkdf } from '@noble/hashes/hkdf.js';
import { hmac } from '@noble/hashes/hmac.js';
import { sha256 } from '@noble/hashes/sha2.js';
import { bytesToHex, concatBytes, hexToBytes, utf8ToBytes } from '@noble/hashes/utils.js';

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
// Browser-portable RNG when available; deterministic HKDF fallback (kept
// from the spike; browsers always take the getRandomValues branch).
export function randomScalarX(password, idA, idB) {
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

export function timingSafeEqualBytes(a, b) {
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

export function u64beBytes(counter) {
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

export { bytesToHex, hexToBytes };
