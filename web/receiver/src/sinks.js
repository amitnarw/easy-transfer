// Receive sinks: where verified chunks land.
//
//   FileSystemSink — File System Access API (preferred when
//     'showDirectoryPicker' in window). Directory handle chosen by button
//     click (user gesture) and kept in memory for the session. Per file:
//     <stem>.et-partial via getFileHandle(create), createWritable(
//     {keepExistingData:true}) + truncate(size) preallocation (Rust
//     set_len), seek-writes via write({type:'write', position, data})
//     after per-chunk BLAKE3 verify (in serve.js), sidecar
//     <stem>.et-bitmap persisted after each verified chunk (store.rs v2
//     bytes), whole-file read-back verify streaming via
//     handle.getFile().stream() (never loads the whole file), finalize
//     via move() when available else copy+delete, sidecar removed.
//     Resume: sidecar+partial existence read from the directory handle.
//
//   BlobSink — fallback when there is no File System Access API. Chunks
//     accumulate in memory per file (same verify/bitmap semantics, no
//     cross-session resume); at finish a download is triggered via an
//     object URL anchor. UI warns above 256 MiB (memory mode).
//
// Path handling mirrors transfer.rs safe_relative + with_extension:
// only Normal/CurDir components; split on '/' and '\'; a leading dot is
// part of the stem (".hidden" -> ".hidden.et-partial").

import { blake3 } from '@noble/hashes/blake3.js';
import { bytesToHex } from '@noble/hashes/utils.js';
import { Bitmap } from './bitmap.js';

// Rust safe_relative (transfer.rs:215-224): only Normal/CurDir components
// allowed; ParentDir/RootDir/Prefix are rejected. Split on both separators
// (Windows sender paths) and drop empty/"." segments.
export function safeRelativeSegments(p) {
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
export function withExtension(fileName, ext) {
  const dot = fileName.lastIndexOf('.');
  const stem = dot > 0 ? fileName.slice(0, dot) : fileName;
  return `${stem}.${ext}`;
}

export function chunkCount(size, chunkSize) {
  return size === 0 ? 0 : Math.ceil(size / chunkSize);
}

export function chunkLen(size, chunkSize, index) {
  const start = index * chunkSize;
  if (start >= size) return 0;
  return Math.min(size - start, chunkSize);
}

async function tryGetFileHandle(dirHandle, name) {
  try {
    return await dirHandle.getFileHandle(name);
  } catch {
    return null;
  }
}

async function readHandleBytes(handle) {
  return new Uint8Array(await (await handle.getFile()).arrayBuffer());
}

// Streaming whole-file BLAKE3 (mirror hash.rs hash_file, 1 MiB buffer):
// reads via the file stream so arbitrarily large files are never held
// in memory. Used by the FS sink for read-back verification.
export async function hashFileHandleBlake3Hex(fileHandle) {
  const file = await fileHandle.getFile();
  const hasher = blake3.create();
  const reader = file.stream().getReader();
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    if (value && value.length > 0) hasher.update(value);
  }
  return bytesToHex(hasher.digest());
}

export class FileSystemSink {
  constructor(dirHandle, log) {
    this.kind = 'fs';
    this.dirHandle = dirHandle;
    this.log = log ?? (() => {});
    this.states = new Map();
  }

  async resolveDir(segments) {
    let dir = this.dirHandle;
    for (const seg of segments) {
      dir = await dir.getDirectoryHandle(seg, { create: true });
    }
    return dir;
  }

  async openFile(entry, manifest) {
    const relative = safeRelativeSegments(entry.path);
    const finalName = relative[relative.length - 1];
    const dirHandle = await this.resolveDir(relative.slice(0, -1));

    // Stable naming (transfer.rs:337-342): with_extension chain.
    const partialName = withExtension(finalName, 'et-partial');
    const bitmapName = withExtension(partialName, 'et-bitmap');

    const n = chunkCount(entry.size, manifest.chunk_size);

    // Resume load: read sidecar + partial existence from the dir handle.
    const existingBitmap = await tryGetFileHandle(dirHandle, bitmapName);
    const existingPartial = await tryGetFileHandle(dirHandle, partialName);
    let bitmap;
    if (existingBitmap && existingPartial) {
      const loaded = Bitmap.fromBytes(
        await readHandleBytes(existingBitmap),
        manifest.transfer_id,
        entry.size,
        entry.chunk_hashes,
      );
      bitmap = loaded.bitmap;
      bitmap.resizeTo(n);
      this.log(`resume: file=${entry.id} sidecar_valid=${loaded.valid} chunks_present=${bitmap.countSet()}/${n}`);
    } else {
      bitmap = new Bitmap(n, manifest.transfer_id, entry.size, entry.chunk_hashes);
    }

    const partialHandle = await dirHandle.getFileHandle(partialName, { create: true });
    const writable = await partialHandle.createWritable({ keepExistingData: true });
    // Preallocate partial to full size: set_len(entry.size) (transfer.rs:367).
    // Idempotent on resume, so always truncate to the manifest size.
    await writable.truncate(entry.size);

    const state = {
      entry,
      dirHandle,
      finalName,
      partialName,
      bitmapName,
      partialHandle,
      bitmapHandle: existingBitmap,
      writable,
      bitmap,
    };
    this.states.set(entry.id, state);
    return state;
  }

  async writeChunk(state, index, offset, payload) {
    // Seek-write at the chunk offset (payload already BLAKE3-verified).
    await state.writable.write({ type: 'write', position: offset, data: payload });
  }

  async persistBitmap(state) {
    if (!state.bitmapHandle) {
      state.bitmapHandle = await state.dirHandle.getFileHandle(state.bitmapName, { create: true });
    }
    const writable = await state.bitmapHandle.createWritable({ keepExistingData: false });
    try {
      await writable.write(state.bitmap.toBytes());
    } finally {
      await writable.close();
    }
  }

  async closeForVerify(state) {
    if (state.writable) {
      await state.writable.close();
      state.writable = null;
    }
  }

  async verifyAndFinalize(state, entry) {
    const whole = await hashFileHandleBlake3Hex(state.partialHandle);
    if (whole !== entry.blake3) {
      throw new Error(`whole-file hash mismatch for ${entry.path}`);
    }
    await this.finalizeMoveOrCopy(state);
    await state.dirHandle.removeEntry(state.bitmapName).catch(() => {});
    return entry.path;
  }

  async finalizeMoveOrCopy(state) {
    // Preferred: atomic-ish rename within the same directory.
    if (typeof state.partialHandle.move === 'function') {
      try {
        await state.partialHandle.move(state.finalName);
        return;
      } catch {
        // Fall through to copy+delete (e.g. destination exists).
      }
    }
    // Fallback: stream-copy partial -> final, then delete the partial.
    const finalHandle = await state.dirHandle.getFileHandle(state.finalName, { create: true });
    const writable = await finalHandle.createWritable({ keepExistingData: false });
    try {
      const file = await state.partialHandle.getFile();
      const reader = file.stream().getReader();
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        if (value && value.length > 0) await writable.write(value);
      }
    } finally {
      await writable.close();
    }
    await state.dirHandle.removeEntry(state.partialName);
  }

  async closeAll() {
    for (const state of this.states.values()) {
      if (state.writable) {
        await state.writable.close().catch(() => {});
        state.writable = null;
      }
    }
  }
}

export class BlobSink {
  constructor(log) {
    this.kind = 'blob';
    this.log = log ?? (() => {});
    this.states = new Map();
  }

  async openFile(entry, manifest) {
    const relative = safeRelativeSegments(entry.path);
    const finalName = relative[relative.length - 1];
    const n = chunkCount(entry.size, manifest.chunk_size);
    // No cross-session resume in memory mode: fresh bitmap + buffer.
    const bitmap = new Bitmap(n, manifest.transfer_id, entry.size, entry.chunk_hashes);
    const state = {
      entry,
      finalName,
      bitmap,
      data: new Uint8Array(entry.size),
    };
    this.states.set(entry.id, state);
    return state;
  }

  async writeChunk(state, index, offset, payload) {
    state.data.set(payload, offset);
  }

  async persistBitmap() {
    // Bitmap lives only in memory for this mode; nothing to persist.
  }

  async closeForVerify() {}

  async verifyAndFinalize(state, entry) {
    const whole = bytesToHex(blake3(state.data));
    if (whole !== entry.blake3) {
      throw new Error(`whole-file hash mismatch for ${entry.path}`);
    }
    const blob = new Blob([state.data], { type: 'application/octet-stream' });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = state.finalName;
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
    // Revoke after the download has had time to start.
    setTimeout(() => URL.revokeObjectURL(url), 30_000);
    return `${state.finalName} (browser download)`;
  }

  async closeAll() {}
}

export function createSink({ dirHandle, log }) {
  if (dirHandle) return new FileSystemSink(dirHandle, log);
  return new BlobSink(log);
}
