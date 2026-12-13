// SPAKE2 (Ed25519Group, role B) + EasyTransfer confirmation/tunnel interop probe.
//
// Primitives are noble-only (@noble/curves, @noble/hashes, @noble/ciphers) so
// the crypto code below can be lifted into a browser later. Node APIs are used
// solely for the file-exchange driver (fs, argv/env) at the bottom; there is
// no node:crypto anywhere in this file.
//
// Fixed test inputs (P4 SPIKE):
//   password = 16 bytes of 0x07
//   idA = ASCII "host-device-id", idB = ASCII "joiner-device-id"
//   yInt = LE-int mod L of 64 bytes each 0xCD (dalek Scalar::random wide form)
//
// Usage: node probe.mjs <a.json> <ts-out.json> <rust-out.json>

import { readFile, rename, unlink, writeFile } from 'node:fs/promises';
import { pathToFileURL } from 'node:url';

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

export const FIXED_PASSWORD = new Uint8Array(16).fill(0x07);
export const FIXED_ID_A = utf8ToBytes('host-device-id');
export const FIXED_ID_B = utf8ToBytes('joiner-device-id');
// 64 bytes of 0xCD interpreted little-endian, reduced mod L. This mirrors
// curve25519-dalek `Scalar::random` / `from_bytes_mod_order_wide` fed with a
// fixed-pattern RNG stream (64 random bytes, wide reduction).
export const FIXED_Y_INT = scalarFromWideLE(new Uint8Array(64).fill(0xcd));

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

// Wide reduction the way dalek `from_bytes_mod_order_wide` does it for a
// 64-byte little-endian input: LE integer mod L.
export function scalarFromWideLE(bytes64) {
  return modL(bytesToBigIntLE(bytes64));
}

// Noble v2 `Point.multiply(bigint)` rejects scalars outside [1, L), whereas
// dalek accepts 0 (identity) and any wide integer. We therefore always
// reduce mod L ourselves first, and map 0 to the identity explicitly.
export function scalarMult(point, scalar) {
  const s = modL(scalar);
  if (s === 0n) return Point.ZERO;
  return point.multiply(s);
}

// HKDF-SHA256 with an empty salt. Empty salt and RustCrypto's `None` salt are
// identical here: both end up as a zero-padded HMAC key (see README).
function hkdfSha256(ikm, info, length) {
  return hkdf(sha256, ikm, new Uint8Array(0), info, length);
}

// spake2 crate `ed25519_hash_to_scalar`: HKDF-SHA256(salt=b"", ikm=pw,
// info=b"SPAKE2 pw", len=48), then those 48 bytes reversed into a LE wide
// scalar — i.e. the big-endian integer of the OKM, mod L.
export function passwordScalar(password) {
  const okm = hkdfSha256(password, utf8ToBytes('SPAKE2 pw'), 48);
  return modL(bytesToBigIntBE(okm));
}

/**
 * Role B (joiner/sender) SPAKE2 finish, EasyTransfer layer included.
 * Returns Uint8Arrays: { w, y, bMsg, K, th, tagA, tagB, kcA, kcB, kb,
 * bSendKey, bRecvKey }.
 */
export function computeRoleB({ password, idA, idB, yInt, aMsg }) {
  if (!(aMsg instanceof Uint8Array) || aMsg.length !== 33) {
    throw new Error(`a_msg must be 33 bytes (0x41 || 32-byte X), got ${aMsg?.length} bytes`);
  }
  if (aMsg[0] !== 0x41) {
    throw new Error(`a_msg must start with 0x41 ('A'), got 0x${aMsg[0].toString(16)}`);
  }

  const w = passwordScalar(password);
  const y = modL(yInt);
  const constM = Point.fromBytes(CONST_M_BYTES);
  const constN = Point.fromBytes(CONST_N_BYTES);

  // start_b: Y = y*G + w*N; b_msg = 0x42 || compress(Y)
  const yPoint = scalarMult(Point.BASE, y).add(scalarMult(constN, w));
  const yBytes = yPoint.toBytes();
  const bMsg = concatBytes(new Uint8Array([0x42]), yBytes);

  // finish (side B): unblinding element is M, scalar negated.
  // K_elem = y * (X + M*(-w)) = y * (X - w*M)
  const xPoint = Point.fromBytes(aMsg.slice(1));
  // Rust `hash_ab` hashes the raw received X bytes, not a re-compression.
  const xBytes = aMsg.slice(1, 33);
  const unblinded = xPoint.add(scalarMult(constM, modL(-w)));
  const kElemBytes = scalarMult(unblinded, y).toBytes();

  // K = SHA256(SHA256(pw) || SHA256(idA) || SHA256(idB) || X || Y || K_elem)
  const K = sha256(
    concatBytes(sha256(password), sha256(idA), sha256(idB), xBytes, yBytes, kElemBytes),
  );

  // EasyTransfer layer (core/transfer-core/src/crypto/pake.rs).
  const th = sha256(concatBytes(aMsg, bMsg)); // A message first, then B
  const kcA = hkdfSha256(K, concatBytes(utf8ToBytes('easytransfer-wan-v1-confirm-a'), th), 32);
  const kcB = hkdfSha256(K, concatBytes(utf8ToBytes('easytransfer-wan-v1-confirm-b'), th), 32);
  const tagA = hmac(sha256, kcA, concatBytes(utf8ToBytes('confirm-a'), th));
  const tagB = hmac(sha256, kcB, concatBytes(utf8ToBytes('confirm-b'), th));
  const kb = hkdfSha256(K, concatBytes(utf8ToBytes('easytransfer-wan-v1'), th), 64);

  return {
    w,
    y,
    bMsg,
    K,
    th,
    tagA,
    tagB,
    kcA,
    kcB,
    kb,
    // Role B: send = Kb[32..64], recv = Kb[0..32] (crossed vs role A).
    bSendKey: kb.slice(32, 64),
    bRecvKey: kb.slice(0, 32),
  };
}

// --- Tunnel frames (core/transfer-core/src/tunnel.rs) ----------------------
// Frame: [0x03] || counter:u64be || ChaCha20Poly1305 ciphertext||tag,
// nonce = 0u32be || counter (12 bytes), no AAD.

export function patternPlaintext(length = 1000) {
  return Uint8Array.from({ length }, (_, i) => i % 251);
}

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

// Decrypts one frame, enforcing type byte, expected counter and AEAD tag.
// Throws Error with a FAIL-ready message on any mismatch.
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

export function verifyPatternPlaintext(plaintext, expectedLength = 1000) {
  if (plaintext.length !== expectedLength) {
    throw new Error(`plaintext length ${plaintext.length}, expected ${expectedLength}`);
  }
  for (let i = 0; i < plaintext.length; i++) {
    if (plaintext[i] !== i % 251) {
      throw new Error(`plaintext[${i}] = ${plaintext[i]}, expected ${i % 251}`);
    }
  }
}

// --- File-exchange driver ---------------------------------------------------

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const DEFAULT_POLL_MS = 120_000;
const POLL_INTERVAL_MS = 100;

function pollBudgetMs() {
  const raw = process.env.PROBE_POLL_MS;
  if (raw === undefined) return DEFAULT_POLL_MS;
  if (!/^\d+$/.test(raw)) {
    throw new Error(`PROBE_POLL_MS must be a non-negative integer (ms), got ${JSON.stringify(raw)}`);
  }
  return Number(raw);
}

// Polls until `path` contains JSON with a string `field`, or the budget
// (per stage) expires. Missing files and partially-written/invalid JSON are
// treated as "not ready yet", mirroring a peer that writes non-atomically.
async function pollForStringField(path, field, timeoutMs, label) {
  const deadline = Date.now() + timeoutMs;
  let lastProblem = 'no readable file yet';
  for (;;) {
    try {
      const text = await readFile(path, 'utf8');
      try {
        const parsed = JSON.parse(text);
        if (parsed && typeof parsed[field] === 'string') return parsed[field];
        lastProblem = `JSON present but no string field "${field}"`;
      } catch (e) {
        lastProblem = `unparseable JSON: ${e.message}`;
      }
    } catch (e) {
      lastProblem = e.code === 'ENOENT' ? 'file not present yet' : e.message;
    }
    const remaining = deadline - Date.now();
    if (remaining <= 0) break;
    await sleep(Math.min(POLL_INTERVAL_MS, remaining));
  }
  throw new Error(
    `timeout after ${timeoutMs}ms waiting for ${label} in ${path} (last: ${lastProblem})`,
  );
}

async function writeJsonAtomic(path, obj) {
  const tmp = `${path}.tmp-${process.pid}`;
  try {
    await writeFile(tmp, `${JSON.stringify(obj, null, 2)}\n`, 'utf8');
    await rename(tmp, path);
  } catch (e) {
    await unlink(tmp).catch(() => {});
    throw e;
  }
}

function parseHexField(hex, label) {
  const cleaned = hex.trim();
  try {
    return hexToBytes(cleaned);
  } catch (e) {
    throw new Error(`${label} is not valid hex: ${e.message}`);
  }
}

async function main(argv) {
  const args = argv.slice(2);
  if (args.length !== 3) {
    console.error('usage: node probe.mjs <a.json> <ts-out.json> <rust-out.json>');
    console.error('  env PROBE_POLL_MS=<ms> overrides the per-stage poll budget (default 120000)');
    return 2;
  }
  const [aPath, tsOutPath, rustOutPath] = args;
  let pollMs;
  try {
    pollMs = pollBudgetMs();
  } catch (e) {
    console.error(`FAIL ${e.message}`);
    return 2;
  }

  // 1. Wait for the Rust probe's role-A message.
  let aMsg;
  try {
    const aHex = await pollForStringField(aPath, 'a_msg', pollMs, 'a_msg');
    aMsg = parseHexField(aHex, 'a_msg');
  } catch (e) {
    console.error(`FAIL ${e.message}`);
    return 1;
  }

  // 2. Derive everything as role B and write ts-out.json.
  let derived;
  let out;
  try {
    derived = computeRoleB({
      password: FIXED_PASSWORD,
      idA: FIXED_ID_A,
      idB: FIXED_ID_B,
      yInt: FIXED_Y_INT,
      aMsg,
    });
    const frameSelf = encryptFrame(derived.bSendKey, 0n, patternPlaintext(1000));
    out = {
      b_msg: bytesToHex(derived.bMsg),
      K: bytesToHex(derived.K),
      th: bytesToHex(derived.th),
      b_send_key: bytesToHex(derived.bSendKey),
      b_recv_key: bytesToHex(derived.bRecvKey),
      own_tag: bytesToHex(derived.tagB),
      peer_tag: bytesToHex(derived.tagA),
      frame_self: bytesToHex(frameSelf),
    };
  } catch (e) {
    console.error(`FAIL computeRoleB: ${e.message}`);
    return 1;
  }
  await writeJsonAtomic(tsOutPath, out);
  console.log(`wrote ${tsOutPath} b_msg=${out.b_msg} K=${out.K}`);

  // 3. Wait for the Rust probe's frame (encrypted under role A's send key,
  //    i.e. our B recv key, counter 0) and verify it.
  let decryptResult;
  try {
    const frameHex = await pollForStringField(rustOutPath, 'frame_from_a', pollMs, 'frame_from_a');
    const frameFromA = parseHexField(frameHex, 'frame_from_a');
    const plaintext = decryptFrame(derived.bRecvKey, frameFromA, 0n);
    verifyPatternPlaintext(plaintext, 1000);
    decryptResult = 'PASS';
  } catch (e) {
    decryptResult = `FAIL ${e.message}`;
  }

  out.decrypt_frame_from_a = decryptResult;
  await writeJsonAtomic(tsOutPath, out);
  console.log(`decrypt_frame_from_a: ${decryptResult}`);
  console.log(
    `RESULT decrypt_frame_from_a=${decryptResult === 'PASS' ? 'PASS' : 'FAIL'} ` +
      `b_msg=${out.b_msg} K=${out.K} th=${out.th} own_tag=${out.own_tag} peer_tag=${out.peer_tag}`,
  );
  return decryptResult === 'PASS' ? 0 : 1;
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
      console.error(`FAIL ${err?.stack ?? err}`);
      process.exitCode = 1;
    });
}
