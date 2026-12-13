// Bitmap sidecar (store.rs v2): header JSON line + packed LSB-first bits.
//   {"v":2,"transfer_id":"...","size":N,"chunk_hashes_sha256":"<hex>"}\n<bits>
// chunk_hashes_sha256 = hex(SHA256(chunk_hashes.join(",")))  (store.rs:38-40)
// In-memory here; persistence (bytes) is the sink's job (FS sidecar file or
// memory-only for the Blob fallback). Byte-compatible with receiver.mjs.

import { sha256 } from '@noble/hashes/sha2.js';
import { bytesToHex, concatBytes } from '@noble/hashes/utils.js';

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();

export function chunkHashesSha256Hex(chunkHashes) {
  return bytesToHex(sha256(textEncoder.encode(chunkHashes.join(','))));
}

export class Bitmap {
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

  toBytes() {
    const header = JSON.stringify({
      v: 2,
      transfer_id: this.transferId,
      size: this.size,
      chunk_hashes_sha256: this.chunkHashesSha256,
    });
    return concatBytes(textEncoder.encode(`${header}\n`), this.bits);
  }

  // Mirror store.rs Bitmap::load / receiver.mjs Bitmap.load: returns
  // {bitmap, valid}; any mismatch/missing/corrupt sidecar yields a fresh
  // bound bitmap. raw === null means "sidecar file does not exist".
  static fromBytes(raw, transferId, size, chunkHashes) {
    const fresh = () => new Bitmap(chunkHashes.length, transferId, size, chunkHashes);
    if (!raw) return { bitmap: fresh(), valid: false };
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
