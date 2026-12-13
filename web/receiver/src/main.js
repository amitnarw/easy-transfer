// EasyTransfer browser receiver (P4) — UI wiring + driver.
//
// Port of the proven Node spike experiments/browser-probe/ts/receiver.mjs:
// register (Ed25519) -> create-room -> PAKE role A -> tunnel -> manifest ->
// prepare prompt (accept/decline before any file is written) ->
// verified chunks -> whole-file verify -> finalize -> Ack.
// Browser seams replacing the spike's fs/path/argv:
//   identity  — Ed25519 seed persisted in localStorage (generated once via
//               crypto.getRandomValues; SPIKE, not exported anywhere)
//   output    — File System Access directory chosen by button click
//               (user gesture), kept in memory for the session; Blob
//               download fallback when the API is unavailable
//   inputs    — pairing generated on this page (hex or typed digits+phrase)

import './style.css';
import { ed25519 } from '@noble/curves/ed25519.js';
import { sha256 } from '@noble/hashes/sha2.js';
import { bytesToHex, hexToBytes } from '@noble/hashes/utils.js';
import { toDataURL } from 'qrcode';
import { b64EncodeStd, b64EncodeUrlNoPad } from './crypto.js';
import { BLOB_WARN_BYTES, generateHexPairing, generateTypedPairing, randomBytes } from './pairing.js';
import { serveStream, TransferDeclinedError } from './serve.js';
import { createSink } from './sinks.js';
import { SignalingClient, TunnelReader, TunnelWriter, runPakeRoleA } from './signaling.js';

const $ = (id) => document.getElementById(id);
const els = {
  signalingUrl: $('signaling-url'),
  alias: $('alias'),
  hexRoom: $('hex-room'),
  hexSecret: $('hex-secret'),
  typedDigits: $('typed-digits'),
  typedPhrase: $('typed-phrase'),
  activePairing: $('active-pairing'),
  pairingQr: $('pairing-qr'),
  pairingQrWrap: $('pairing-qr-wrap'),
  pairingQrPlaceholder: $('pairing-qr-placeholder'),
  generateHex: $('generate-hex'),
  generateTyped: $('generate-typed'),
  chooseDestination: $('choose-destination'),
  destinationLabel: $('destination-label'),
  destinationMode: $('destination-mode'),
  start: $('start-receiving'),
  stop: $('stop-receiving'),
  status: $('status'),
  error: $('error'),
  prepare: $('prepare'),
  prepareMeta: $('prepare-meta'),
  prepareFiles: $('prepare-files'),
  prepareWarn: $('prepare-warn'),
  prepareAccept: $('prepare-accept'),
  prepareDecline: $('prepare-decline'),
  progress: $('progress'),
  progressText: $('progress-text'),
  log: $('log'),
};

const SIGNALING_KEY = 'et.signaling_url';
const ALIAS_KEY = 'et.alias';
// SPIKE identity persistence (browser build): 32-byte Ed25519 seed, hex,
// generated once. Never exported; clearing site data rotates the device_id.
const SEED_KEY = 'et.seed_hex';
const DEFAULT_TIMEOUT_MS = 600_000; // receiver.mjs --timeout-ms default

const supportsFsAccess = 'showDirectoryPicker' in window;

// ---------------------------------------------------------------- log/status

function timestamp() {
  const d = new Date();
  const pad = (n, w = 2) => String(n).padStart(w, '0');
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}.${pad(d.getMilliseconds(), 3)}`;
}

function log(...args) {
  const line = args.map((a) => (typeof a === 'string' ? a : String(a))).join(' ');
  console.log('[receiver]', ...args);
  const div = document.createElement('div');
  div.textContent = `${timestamp()}  [receiver] ${line}`;
  els.log.appendChild(div);
  els.log.scrollTop = els.log.scrollHeight;
}

function setStatus(text) {
  els.status.textContent = text;
}

function showError(err) {
  els.error.hidden = false;
  els.error.textContent = `Error: ${err?.stack ?? err}`;
  log(`error: ${err?.message ?? err}`);
}

function clearError() {
  els.error.hidden = true;
  els.error.textContent = '';
}

function formatBytes(n) {
  if (n >= 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(2)} MiB`;
  if (n >= 1024) return `${(n / 1024).toFixed(1)} KiB`;
  return `${n} B`;
}

function setProgress(done, total) {
  els.progress.max = total > 0 ? total : 100;
  els.progress.value = done;
  const pct = total > 0 ? Math.floor((done / total) * 100) : 0;
  els.progressText.textContent = `${formatBytes(done)} / ${formatBytes(total)} (${pct}%)`;
}

// ---------------------------------------------------------------- persistence

function storageGet(key) {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function storageSet(key, value) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* storage unavailable (private mode etc.); in-memory only */
  }
}

// Ed25519 seed: load the persisted 32-byte hex seed, or generate + store
// one. This replaces the spike's fixed PROBE_SEED_HEX (SPIKE ONLY).
function getOrCreateSeed() {
  const stored = storageGet(SEED_KEY);
  if (stored && /^[0-9a-fA-F]{64}$/.test(stored.trim())) {
    return hexToBytes(stored.trim());
  }
  const seed = randomBytes(32);
  storageSet(SEED_KEY, bytesToHex(seed));
  if (!stored) log('identity: generated a new persisted Ed25519 seed in localStorage (SPIKE)');
  return seed;
}

// Cached identity derived from the persisted seed: device_id and pubkey
// are the same values startReceiving has always registered with; fp is
// the browser analogue of the native QR `fp` (native = hex SHA-256 of
// the TLS certificate DER; browsers have no cert, so hex SHA-256 of the
// raw pubkey — same 64-hex shape, bound to the same key).
let cachedIdentity = null;
function getIdentity() {
  if (!cachedIdentity) {
    const seed = getOrCreateSeed();
    const pubkeyBytes = ed25519.getPublicKey(seed);
    const pubkeyHash = sha256(pubkeyBytes);
    cachedIdentity = {
      seed,
      pubkeyBytes,
      deviceId: b64EncodeUrlNoPad(pubkeyHash),
      fingerprintHex: bytesToHex(pubkeyHash),
      pubkeyB64: b64EncodeStd(pubkeyBytes),
    };
  }
  return cachedIdentity;
}

// ------------------------------------------------------------------- pairing

let activePairing = null;
let hexPairing = null;
let typedPairing = null;

// WAN QR v2 payload — mirrors the native desktop (apps/desktop/src/App.tsx)
// and Android (MainActivity.kt) format field-for-field:
//   {v:2, name, room:<hex>, secret:<hex>, pk:<b64 std raw pubkey>,
//    fp:<64-hex fingerprint>, sig_url}
// room/secret are the ACTIVE pairing's hex values (for a typed pairing
// these are hex(ASCII digits) / hex(phrase bytes), exactly the native
// typed_room_hex/typed_secret_hex, so a native scanner fills equivalent
// hex fields). fp is the browser analogue noted in getIdentity.
let qrRenderSeq = 0;
async function renderQrCode() {
  const seq = ++qrRenderSeq;
  if (!activePairing) {
    els.pairingQrWrap.hidden = true;
    els.pairingQr.removeAttribute('src');
    els.pairingQrPlaceholder.hidden = false;
    return;
  }
  const identity = getIdentity();
  const payload = JSON.stringify({
    v: 2,
    name: els.alias.value.trim() || 'BrowserReceiver',
    room: activePairing.roomIdHex,
    secret: bytesToHex(activePairing.secretBytes),
    pk: identity.pubkeyB64,
    fp: identity.fingerprintHex,
    sig_url: els.signalingUrl.value.trim(),
  });
  try {
    const dataUrl = await toDataURL(payload, { width: 256, margin: 2 });
    if (seq !== qrRenderSeq) return; // superseded by a newer pairing/field change
    els.pairingQr.src = dataUrl;
    els.pairingQr.dataset.payload = payload;
    els.pairingQrWrap.hidden = false;
    els.pairingQrPlaceholder.hidden = true;
  } catch (e) {
    log(`pairing QR render failed: ${e?.message ?? e}`);
  }
}

function renderPairings() {
  if (hexPairing) {
    els.hexRoom.textContent = hexPairing.roomDisplay;
    els.hexSecret.textContent = hexPairing.secretDisplay;
  }
  if (typedPairing) {
    els.typedDigits.textContent = typedPairing.digits;
    els.typedPhrase.textContent = typedPairing.phrase;
  }
  els.activePairing.textContent =
    activePairing?.mode === 'typed'
      ? 'Active pairing: typed (sender uses the digits as its room and the phrase as its secret)'
      : 'Active pairing: hex';
  void renderQrCode();
}

$('generate-hex').addEventListener('click', () => {
  hexPairing = generateHexPairing();
  activePairing = hexPairing;
  renderPairings();
  log(`pairing generated (hex): room=${hexPairing.roomIdHex}`);
});

$('generate-typed').addEventListener('click', () => {
  typedPairing = generateTypedPairing();
  activePairing = typedPairing;
  renderPairings();
  log(`pairing generated (typed): digits=${typedPairing.digits} phrase=${typedPairing.phrase}`);
});

document.querySelectorAll('[data-copy]').forEach((btn) => {
  btn.addEventListener('click', async () => {
    const target = $(btn.dataset.copy);
    const text = target?.textContent ?? '';
    if (!text || text === '—') return;
    try {
      await navigator.clipboard.writeText(text);
      log(`copied ${btn.dataset.copy} to clipboard`);
    } catch {
      const ta = document.createElement('textarea');
      ta.value = text;
      document.body.appendChild(ta);
      ta.select();
      document.execCommand('copy');
      ta.remove();
      log(`copied ${btn.dataset.copy} to clipboard (fallback)`);
    }
  });
});

// ----------------------------------------------------------------- signaling

const savedSignaling = storageGet(SIGNALING_KEY);
if (savedSignaling) {
  els.signalingUrl.value = savedSignaling;
} else if (import.meta.env?.VITE_SIGNALING_URL) {
  // Hosted build default (e.g. Vercel env): a public wss:// signaling
  // endpoint. A saved per-browser value above always wins.
  els.signalingUrl.value = import.meta.env.VITE_SIGNALING_URL;
}
const savedAlias = storageGet(ALIAS_KEY);
if (savedAlias) els.alias.value = savedAlias;
els.signalingUrl.addEventListener('change', () => {
  storageSet(SIGNALING_KEY, els.signalingUrl.value.trim());
  void renderQrCode();
});
els.alias.addEventListener('change', () => {
  storageSet(ALIAS_KEY, els.alias.value.trim());
  void renderQrCode();
});

// ---------------------------------------------------------------- destination

let dirHandle = null; // File System Access handle, in memory for the session

if (supportsFsAccess) {
  els.destinationMode.textContent =
    'File System Access is available: choose a folder and received files stream straight to disk (resumable).';
} else {
  els.chooseDestination.disabled = true;
  els.destinationLabel.textContent = 'Memory mode (browser downloads)';
  els.destinationMode.textContent =
    'This browser has no File System Access API, so files are assembled in memory and handed to the browser download manager at the end. Memory mode is capped — the UI warns above 256 MiB; large transfers need Chromium/Edge with File System Access.';
  els.destinationMode.classList.add('warn');
}

els.chooseDestination.addEventListener('click', async () => {
  try {
    // Must be called from a user gesture (this click).
    dirHandle = await window.showDirectoryPicker({ mode: 'readwrite' });
    els.destinationLabel.textContent = `Folder: ${dirHandle.name}`;
    log(`destination folder chosen: ${dirHandle.name}`);
  } catch (e) {
    showError(e);
  }
});

// ------------------------------------------------------------------- receive

let running = false;
let currentClient = null;
let abortController = null;

function setRunningUI(isRunning) {
  running = isRunning;
  els.start.disabled = isRunning;
  els.stop.disabled = !isRunning;
  els.generateHex.disabled = isRunning;
  els.generateTyped.disabled = isRunning;
  els.chooseDestination.disabled = isRunning || !supportsFsAccess;
}

els.stop.addEventListener('click', () => {
  // Stop during the prepare prompt resolves it as decline/cancel so
  // serveStream can answer accept=false (best effort) instead of hanging.
  resolvePendingPrepare(false);
  abortController?.abort();
  try {
    currentClient?.close();
  } catch {
    /* already closed */
  }
  setStatus('Cancelled by user');
  log('cancelled by user (closing signaling connection)');
});

// Prepare prompt: shown after manifest parse and BEFORE any sink file is
// created (serve.js awaits this). Resolves true on Accept, false on
// Decline or Stop. Start stays disabled for the whole run (setRunningUI),
// so it cannot be pressed while the prompt is pending.
let pendingPrepareResolve = null;
function resolvePendingPrepare(accepted) {
  if (!pendingPrepareResolve) return;
  const resolve = pendingPrepareResolve;
  pendingPrepareResolve = null;
  els.prepare.hidden = true;
  resolve(accepted);
}
els.prepareAccept.addEventListener('click', () => {
  log('prepare prompt: user clicked Accept');
  resolvePendingPrepare(true);
});
els.prepareDecline.addEventListener('click', () => {
  log('prepare prompt: user clicked Decline');
  resolvePendingPrepare(false);
});

function promptPrepare(manifest, totalBytes, sinkKind) {
  const senderAlias = typeof manifest.sender_alias === 'string' ? manifest.sender_alias : '';
  els.prepareMeta.textContent =
    `From: ${senderAlias || '(no alias)'} · transfer_id=${manifest.transfer_id} · ` +
    `${manifest.files.length} file(s), ${formatBytes(totalBytes)} total`;

  els.prepareFiles.innerHTML = '';
  const table = document.createElement('table');
  const thead = document.createElement('tr');
  for (const h of ['Path', 'Size', 'Chunks']) {
    const th = document.createElement('th');
    th.textContent = h;
    thead.appendChild(th);
  }
  table.appendChild(thead);
  for (const f of manifest.files) {
    const tr = document.createElement('tr');
    for (const cell of [f.path, `${f.size} bytes (${formatBytes(f.size)})`, String(f.chunk_hashes.length)]) {
      const td = document.createElement('td');
      td.textContent = cell;
      tr.appendChild(td);
    }
    table.appendChild(tr);
  }
  els.prepareFiles.appendChild(table);

  if (sinkKind === 'blob' && totalBytes > BLOB_WARN_BYTES) {
    els.prepareWarn.hidden = false;
    els.prepareWarn.textContent =
      `Warning: this transfer is ${formatBytes(totalBytes)} (> 256 MiB) but memory/blob mode is capped — ` +
      'the whole file must fit in RAM. Use Chromium/Edge with File System Access for large transfers.';
    log(`warning: total ${totalBytes} bytes exceeds the 256 MiB memory-mode cap (blob sink)`);
  } else {
    els.prepareWarn.hidden = true;
    els.prepareWarn.textContent = '';
  }

  els.prepare.hidden = false;
  setStatus('Incoming transfer — accept or decline to continue…');
  log(
    `prepare prompt: ${manifest.files.length} file(s), ${formatBytes(totalBytes)} total ` +
      `(${manifest.files.map((f) => f.path).join(', ')}) — awaiting user decision`,
  );
  return new Promise((resolve) => {
    pendingPrepareResolve = resolve;
  });
}

els.start.addEventListener('click', () => {
  void startReceiving();
});

async function startReceiving() {
  if (running) return;
  clearError();
  els.prepare.hidden = true;
  setProgress(0, 0);

  const signalingUrl = els.signalingUrl.value.trim();
  const alias = els.alias.value.trim() || 'BrowserReceiver';
  if (!signalingUrl) {
    showError(new Error('signaling URL is empty'));
    return;
  }
  if (!activePairing) {
    showError(new Error('generate a pairing first'));
    return;
  }
  if (supportsFsAccess && !dirHandle) {
    showError(
      new Error('choose a destination folder first (button above) — File System Access needs a user gesture'),
    );
    return;
  }
  storageSet(SIGNALING_KEY, signalingUrl);
  storageSet(ALIAS_KEY, alias);

  abortController = new AbortController();
  const isCancelled = () => abortController.signal.aborted;
  const deadlineAt = Date.now() + DEFAULT_TIMEOUT_MS;
  setRunningUI(true);
  setStatus('Connecting to signaling…');

  // Identity (SPIKE persistence — see getOrCreateSeed/getIdentity).
  const { seed, pubkeyBytes, deviceId } = getIdentity();
  log(`identity device_id=${deviceId} alias=${alias} pubkey=${bytesToHex(pubkeyBytes)}`);

  let client = null;
  try {
    client = await SignalingClient.connect(
      signalingUrl,
      {
        deviceId,
        pubkeyBytes,
        alias,
        signMessage: (msg) => ed25519.sign(msg, seed),
      },
      deadlineAt,
      log,
    );
    currentClient = client;
    setStatus(`Registered as ${deviceId} — creating room…`);

    client.roomIdHex = activePairing.roomIdHex;
    client.sendJson({ type: 'create-room', room_id: activePairing.roomIdHex });
    const created = await client.waitForType('room-created', deadlineAt);
    log(`room-created room_id=${created.room_id ?? activePairing.roomIdHex}`);

    // READY is logged BEFORE the peer joins (receiver.mjs parity), mirroring
    // the spike's flushed READY line so a launcher can start the sender.
    console.log(`READY ${deviceId} ${activePairing.roomIdHex}`);
    log(`READY ${deviceId} ${activePairing.roomIdHex}`);
    setStatus('Room created — waiting for the sender to join… (show them the active pairing above)');

    const joined = await client.waitForType('room-peer-joined', deadlineAt);
    log(
      `room-peer-joined peer_device_id=${client.peerDeviceId ?? joined.peer_device_id ?? '(unknown)'}`,
    );
    setStatus('Sender joined — running PAKE…');

    const keys = await runPakeRoleA(client, activePairing.secretBytes, deviceId, deadlineAt, log);
    log(`pake complete send_key=${bytesToHex(keys.sendKey)} recv_key=${bytesToHex(keys.recvKey)}`);
    setStatus('PAKE complete — receiving…');

    const sink = createSink({ dirHandle: supportsFsAccess ? dirHandle : null, log });
    const reader = new TunnelReader(client, keys.recvKey, deadlineAt);
    const writer = new TunnelWriter(client, keys.sendKey);
    await serveStream(reader, writer, sink, {
      log,
      isCancelled,
      onPrepare: (manifest, totalBytes, sinkKind) => promptPrepare(manifest, totalBytes, sinkKind),
      onProgress: (done, total) => setProgress(done, total),
    });

    setStatus('Transfer complete');
    log('transfer complete');
  } catch (err) {
    if (err instanceof TransferDeclinedError || err?.name === 'TransferDeclinedError') {
      setStatus('Transfer declined by user');
      log('transfer declined by user (no files written)');
    } else if (isCancelled() || err?.name === 'AbortError') {
      setStatus('Cancelled by user');
      log('cancelled by user');
    } else {
      setStatus('Error');
      showError(err);
    }
  } finally {
    resolvePendingPrepare(false);
    els.prepare.hidden = true;
    try {
      client?.close();
    } catch {
      /* already closed */
    }
    currentClient = null;
    setRunningUI(false);
  }
}

// Initial state: a hex pairing is ready to show immediately.
hexPairing = generateHexPairing();
activePairing = hexPairing;
renderPairings();
setProgress(0, 0);
log(
  supportsFsAccess
    ? 'ready (File System Access available — choose a destination folder, then Start receiving)'
    : 'ready (no File System Access API — memory/blob downloads)',
);
