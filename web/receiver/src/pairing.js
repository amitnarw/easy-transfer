// Pairing generation (browser is host/receiver; the native sender only
// derives). Mirrors core/transfer-core/src/crypto/wordlist.rs:
//   - random_below: rejection sampling on 4-byte LE u32 (no modulo bias)
//   - typed: 6 zero-padded digits + 6 EFF-short words joined '-'
//   - hex: 16 random bytes each for room + secret
// Sender-side derivations that the generated values must match:
//   room_id bytes = ASCII digits; signaling room key = hex(digits bytes)
//   password      = normalized phrase bytes (lowercase, split on
//                   whitespace/-/_/,, join '-')

import { bytesToHex, utf8ToBytes } from '@noble/hashes/utils.js';
import { EFF_SHORT_WORDS } from './wordlist.js';

export const BLOB_WARN_BYTES = 256 * 1024 * 1024;

/** Uniform random value in 0..n via crypto.getRandomValues rejection
 *  sampling (wordlist.rs random_below: LE u32, limit = 2^32 - 2^32 % n). */
export function randomBelow(n) {
  if (!Number.isInteger(n) || n <= 0) throw new Error(`randomBelow: bad n=${n}`);
  const limit = 2 ** 32 - (2 ** 32 % n);
  const buf = new Uint8Array(4);
  for (;;) {
    globalThis.crypto.getRandomValues(buf);
    const value = (buf[0] | (buf[1] << 8) | (buf[2] << 16) | (buf[3] << 24)) >>> 0;
    if (value < limit) return value % n;
  }
}

export function randomBytes(n) {
  const bytes = new Uint8Array(n);
  globalThis.crypto.getRandomValues(bytes);
  return bytes;
}

/** normalize_phrase (wordlist.rs): lowercase, split on whitespace, '-',
 *  '_' or ',', drop empty tokens, join '-'. */
export function normalizePhrase(s) {
  return String(s)
    .toLowerCase()
    .split(/[\s\-_,]+/)
    .filter((t) => t.length > 0)
    .join('-');
}

/** typed_room_hex: lowercase hex of the digit string's ASCII bytes. */
export function typedRoomHex(digits) {
  return bytesToHex(utf8ToBytes(digits));
}

/** typed_secret_hex(decoded): normalized phrase's UTF-8 bytes. */
export function typedSecretBytes(phrase) {
  return utf8ToBytes(normalizePhrase(phrase));
}

/** (a) Hex pairing: 16 random bytes each, lowercase hex (32 chars).
 *  Secret bytes are the raw 16 bytes (receiver.mjs --secret hex decode). */
export function generateHexPairing() {
  const roomBytes = randomBytes(16);
  const secretBytes = randomBytes(16);
  const roomIdHex = bytesToHex(roomBytes);
  const secretHex = bytesToHex(secretBytes);
  return {
    mode: 'hex',
    roomIdHex,
    roomDisplay: roomIdHex,
    secretDisplay: secretHex,
    secretBytes,
    digits: null,
    phrase: null,
  };
}

/** (b) Typed pairing: 6 zero-padded digits + 6 EFF-short words joined '-'.
 *  room_id = hex(ASCII digits); password = normalized phrase bytes. */
export function generateTypedPairing() {
  const digits = String(randomBelow(1_000_000)).padStart(6, '0');
  const phrase = Array.from({ length: 6 }, () => EFF_SHORT_WORDS[randomBelow(EFF_SHORT_WORDS.length)]).join('-');
  const normalized = normalizePhrase(phrase);
  return {
    mode: 'typed',
    roomIdHex: typedRoomHex(digits),
    roomDisplay: digits,
    secretDisplay: normalized,
    secretBytes: utf8ToBytes(normalized),
    digits,
    phrase: normalized,
  };
}
