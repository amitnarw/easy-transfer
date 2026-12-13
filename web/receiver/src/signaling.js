// Signaling client + tunnel plaintext stream + PAKE exchange driver (role A).
// Ported faithfully from experiments/browser-probe/ts/receiver.mjs:
// AsyncQueue, SignalingClient (FIFO relay buffering from socket open, peer
// capture, register), TunnelReader/TunnelWriter (strict counters,
// length-prefixed JSON framing, readExact), runPakeRoleA (0x00 hello
// fallback). Only the logger and cancellation hook are added for the UI.

import { concatBytes } from '@noble/hashes/utils.js';
import {
  RELAY_CLOSE,
  RELAY_CONFIRM,
  RELAY_FRAME,
  RELAY_HELLO,
  RELAY_PAKE,
  MAX_FRAME_PLAINTEXT,
  b64DecodeStd,
  b64EncodeStd,
  decryptFrame,
  encryptFrame,
  finishRoleA,
  randomScalarX,
  startRoleA,
  timingSafeEqualBytes,
  u64beBytes,
} from './crypto.js';

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();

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

export class SignalingClient {
  constructor(ws, ownDeviceId, log) {
    this.ws = ws;
    this.ownDeviceId = ownDeviceId;
    this.log = log ?? (() => {});
    this.roomIdHex = null;
    this.peerDeviceId = null;
    this.relayQueue = new AsyncQueue('relay payload');
    this.controlQueue = new AsyncQueue('signaling control message');
    this.closedError = null;
  }

  static async connect(signalingUrl, { deviceId, pubkeyBytes, alias, signMessage }, deadlineAt, log) {
    const ws = new WebSocket(signalingUrl);
    // Relay payloads arrive as base64 JSON text; arraybuffer keeps any
    // binary frame decodable by onMessage's view handling.
    ws.binaryType = 'arraybuffer';
    const client = new SignalingClient(ws, deviceId, log);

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
      this.log('ignoring non-JSON signaling message');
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
      this.log(`skipping signaling message type=${t || '(none)'} while waiting for '${type}'`);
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

export class TunnelReader {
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

export class TunnelWriter {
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

export async function runPakeRoleA(client, secret, ownDeviceId, deadlineAt, log) {
  const idA = textEncoder.encode(ownDeviceId);
  const note = log ?? client.log ?? (() => {});

  const start = (peerDeviceId) => {
    const idB = textEncoder.encode(peerDeviceId);
    const xInt = randomScalarX(secret, idA, idB);
    return startRoleA({ password: secret, idA, idB, xInt });
  };

  let bufferedPeerPake = null;
  let state;
  if (client.peerDeviceId) {
    state = start(client.peerDeviceId);
    note(`pake start (role A), peer=${client.peerDeviceId}`);
  } else {
    // 0x00 hello fallback (transfer.rs:902-923): announce our id, then
    // learn the peer's from its hello or its PAKE message's `from`.
    const hello = concatBytes(new Uint8Array([RELAY_HELLO]), textEncoder.encode(ownDeviceId));
    await client.sendRelayPayload(hello);
    note('pake: sent 0x00 hello, awaiting peer device_id');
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
    note(`pake start (role A, hello fallback), peer=${client.peerDeviceId}`);
  }

  await client.sendRelayPayload(concatBytes(new Uint8Array([RELAY_PAKE]), state.aMsg));
  note('pake: sent PAKE msg (0x01)');

  const peerPayload =
    bufferedPeerPake ??
    (await recvRelayClassified(client, RELAY_PAKE, 'pake exchange', deadlineAt));
  note('pake: received peer PAKE msg, finishing');
  const keys = finishRoleA(state, peerPayload.slice(1));

  // Both sides send their tag first, then verify the peer's (transfer.rs:951-963).
  await client.sendRelayPayload(concatBytes(new Uint8Array([RELAY_CONFIRM]), keys.ownTag));
  note('pake: sent confirm tag (0x02), awaiting peer tag');
  const peerTagPayload = await recvRelayClassified(client, RELAY_CONFIRM, 'pake confirmation', deadlineAt);
  const peerTag = peerTagPayload.slice(1);
  if (peerTag.length !== 32 || !timingSafeEqualBytes(peerTag, keys.peerTag)) {
    throw new Error('pake confirmation failed');
  }
  note('pake: confirmation verified');
  return keys;
}
