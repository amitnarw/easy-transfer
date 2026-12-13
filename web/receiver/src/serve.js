// File protocol over the tunnel plaintext (mirror transfer.rs serve_stream
// lines 271-491 exactly, as in receiver.mjs): manifest -> prepare gate ->
// PrepareResponse -> chunk loop -> __FINISH__ -> whole-file verify ->
// finalize -> Ack. The prepare gate mirrors the Rust receiver: the embedder
// decides BEFORE any partial/sink file is created; a decline is answered
// in-band with PrepareResponse accept=false (transfer.rs:308-315) and this
// promise rejects with TransferDeclinedError. With no onPrepare hook the
// transfer is auto-accepted (backcompat with callers that pass none).
// Sink-agnostic: bytes land via the sink chosen in the UI (FS Access disk
// streaming, or in-memory Blob fallback).

import { blake3 } from '@noble/hashes/blake3.js';
import { bytesToHex } from '@noble/hashes/utils.js';
import { chunkLen } from './sinks.js';

const textDecoder = new TextDecoder();

const FINISH_ID = '__FINISH__';

/** Distinguishable decline outcome: the user (or Stop during the prompt)
 *  rejected the transfer before any sink file was created. */
export class TransferDeclinedError extends Error {
  constructor() {
    super('transfer declined by user');
    this.name = 'TransferDeclinedError';
  }
}

function requireSafeNonNegativeInt(value, label) {
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new Error(`${label} must be a non-negative integer, got ${value}`);
  }
  return value;
}

function validateManifest(manifest) {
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
}

/**
 * @param reader TunnelReader, writer TunnelWriter, sink FileSystemSink|BlobSink
 * @param hooks { log(msg), isCancelled(),
 *                onPrepare(manifest, totalBytes, sinkKind) -> Promise<boolean>,
 *                onProgress(bytesDone, totalBytes) }
 * onPrepare defaults to async () => true (auto-accept) when not supplied.
 * It is awaited after manifest parse and BEFORE any sink file is created;
 * resolving false declines the transfer (see TransferDeclinedError).
 */
export async function serveStream(reader, writer, sink, hooks) {
  const log = hooks.log ?? (() => {});
  const isCancelled = hooks.isCancelled ?? (() => false);
  const throwIfCancelled = () => {
    if (isCancelled()) {
      const err = new Error('cancelled by user');
      err.name = 'AbortError';
      throw err;
    }
  };

  const manifestBytes = await reader.readMsg();
  let manifest;
  try {
    manifest = JSON.parse(textDecoder.decode(manifestBytes));
  } catch (e) {
    throw new Error(`invalid manifest JSON: ${e.message}`);
  }
  validateManifest(manifest);

  const senderAlias = typeof manifest.sender_alias === 'string' ? manifest.sender_alias : '';
  log(
    `manifest transfer_id=${manifest.transfer_id} chunk_size=${manifest.chunk_size} ` +
      `sender_alias=${JSON.stringify(senderAlias)} files=${manifest.files.length}`,
  );
  for (const f of manifest.files) {
    log(`  incoming file path=${f.path} size=${f.size} chunks=${f.chunk_hashes.length}`);
  }
  const totalBytes = manifest.files.reduce((sum, f) => sum + f.size, 0);

  // Prepare gate (mirror transfer.rs:283-316): decide BEFORE creating any
  // partial/sink file. A decline is answered in-band with
  // PrepareResponse accept=false so the sender fails cleanly with
  // "receiver rejected transfer" instead of hanging; the caller then
  // closes the tunnel. No chunks have been consumed for writing at this
  // point (the sender waits for PrepareResponse before sending chunks).
  const onPrepare = hooks.onPrepare ?? (async () => true);
  if (hooks.onPrepare) {
    log('awaiting user decision on incoming transfer (prepare prompt)…');
  } else {
    log('auto-accepting transfer (no onPrepare callback)');
  }
  const accepted = await onPrepare(manifest, totalBytes, sink.kind);
  if (!accepted) {
    try {
      await writer.writeMsg({ session_id: '', bitmaps: {}, accept: false });
      log('sent PrepareResponse accept=false (transfer declined)');
    } catch {
      // Tunnel already gone (e.g. Stop closed the socket) — the decline
      // still stands; the sender sees the clean close from the caller.
    }
    throw new TransferDeclinedError();
  }
  log('transfer accepted by user');

  const partials = new Map(); // file_id -> sink state
  const bitmaps = {};

  try {
    for (const entry of manifest.files) {
      throwIfCancelled();
      const state = await sink.openFile(entry, manifest);
      bitmaps[entry.id] = state.bitmap.toHex();
      partials.set(entry.id, state);
    }

    // Progress starts at whatever a resumed bitmap already covers.
    let bytesDone = 0;
    for (const entry of manifest.files) {
      const state = partials.get(entry.id);
      for (let i = 0; i < state.bitmap.n; i++) {
        if (state.bitmap.get(i)) bytesDone += chunkLen(entry.size, manifest.chunk_size, i);
      }
    }
    hooks.onProgress?.(bytesDone, totalBytes);

    await writer.writeMsg({
      session_id: manifest.transfer_id,
      bitmaps,
      accept: true,
    });
    log('sent PrepareResponse accept=true');

    // Bounded inflow, serve side (strictly one chunk at a time): the next
    // chunk header/payload is never read until the current chunk is
    // verified AND its sink write (+bitmap persist) has been awaited.
    // Reader-side queueing between frames is capped in signaling.js
    // (RELAY_QUEUE_CAP); this loop is the consumer that drains it.
    let chunksDone = 0;
    for (;;) {
      throwIfCancelled();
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
      throwIfCancelled();
      const got = bytesToHex(blake3(payload));
      if (got !== hdr.hash) {
        throw new Error(`chunk ${hdr.index} hash mismatch`);
      }

      const offset = hdr.index * manifest.chunk_size;
      await sink.writeChunk(partial, hdr.index, offset, payload);
      await sink.persistBitmap(partial);

      chunksDone += 1;
      bytesDone = Math.min(totalBytes, bytesDone + hdr.len);
      hooks.onProgress?.(bytesDone, totalBytes);
      log(`chunk file=${hdr.file_id} index=${hdr.index} len=${hdr.len} verified+written (${chunksDone} chunks)`);
    }

    // Close writables before verify/rename (Windows cannot rename open files);
    // the FS sink streams the partial back for read-back verification.
    for (const state of partials.values()) {
      await sink.closeForVerify(state);
    }

    // Verify whole files, then finalize partial -> final (transfer.rs:468-480).
    for (const entry of manifest.files) {
      throwIfCancelled();
      const state = partials.get(entry.id);
      const finalLabel = await sink.verifyAndFinalize(state, entry);
      log(`complete file=${entry.path} size=${entry.size} -> ${finalLabel}`);
    }
  } finally {
    await sink.closeAll().catch(() => {});
  }

  await writer.writeMsg({ ok: true, message: 'complete' });
  log('sent Ack ok=true message=complete');
  const hw = reader.highWaterFrames ?? reader.client?.relayHighWaterFrames ?? 0;
  log(
    `tunnel inflow high-water mark: max queued frames=${hw} ` +
      `(cap ${reader.client?.relayCap ?? 64} decoded relay frames; ` +
      'browser socket may still buffer raw bytes underneath)',
  );
}
