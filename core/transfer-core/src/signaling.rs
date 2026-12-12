//! Signaling client (P3 Phase 1, docs/14 D5): WebSocket text-JSON to a
//! signaling server, challenge/register auth, rooms, and opaque relay
//! of PAKE / tunnel payloads between the two room members.
//!
//! Wire contract (client side; the server implements the same):
//! `{signaling_url}` is the full WebSocket endpoint, e.g.
//! `ws://127.0.0.1:8787/v1/ws` (or `wss://…/v1/ws`).
//!
//! 1. Server → `{"type":"challenge","nonce":"<string>"}`
//! 2. Client → `{"type":"register","device_id":…, "pubkey":<b64 std raw
//!    Ed25519 pubkey>, "alias":…, "device_type":…, "version":"1.0",
//!    "caps":["wan-tunnel"], "ts":<unix seconds>,
//!    "sig":<b64 std Ed25519 sig over "{nonce}|{device_id}|{alias}|{ts}">}`
//! 3. Server → `{"type":"registered",…}`
//! 4. Client → `{"type":"create-room"|"join-room","room_id":"<hex>"}`
//!    (receiver creates, sender joins), then awaits
//!    `{"type":"room-peer-joined",…}`. The peer's device_id is taken
//!    from `peer_device_id`/`device_id`/`from`/`peer_id` (top level or
//!    under `peer`) on that message, else from relay `from` fields. If
//!    the room handshake discloses no peer id at all (bare
//!    `room-peer-joined`), each side first relays a `0x00 || own
//!    device_id` hello so the peer learns it before PAKE starts.
//! 5. Relay, both ways: `{"type":"relay","room_id":"<hex>",
//!    "data":<b64 std payload>}`; the server forwards it to the other
//!    room member adding `"from":"<sender device_id>"`. Payload first
//!    byte classifies: `0x01` PAKE, `0x02` confirm tag, `0x03` tunnel
//!    frame, `0x04` tunnel close (see `crate::tunnel`).
//!
//! Relay payloads that arrive during the handshake waits are buffered
//! in arrival order and handed to PAKE/tunnel consumers first, so a
//! peer that races ahead never loses bytes. All waits poll the cancel
//! token every ~100 ms.

use crate::crypto::Identity;
use crate::transfer::{check_cancelled, CancelToken};
use crate::tunnel::{TunnelStream, RELAY_CHANNEL_CAPACITY};
use anyhow::Context;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use futures_util::{FutureExt, SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::protocol::Message;
use tokio_tungstenite::WebSocketStream;

type WsStream = WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
type WsWriter = futures_util::stream::SplitSink<WsStream, Message>;
type WsReader = futures_util::stream::SplitStream<WsStream>;

const WAIT_POLL: Duration = Duration::from_millis(100);

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Capabilities advertised in `register` (the server ignores the
/// list today; clients gate features off it later).
fn register_caps() -> Vec<&'static str> {
    let mut caps = vec!["wan-tunnel"];
    if cfg!(feature = "direct-iroh") {
        caps.push("wan-p2p");
    }
    caps
}

/// `device_id` derivation (must match `crypto::Identity` and the
/// server): base64url-no-pad of SHA-256 over the raw Ed25519 pubkey.
#[cfg(feature = "direct-iroh")]
pub(crate) fn device_id_for_pubkey(pubkey: &[u8; 32]) -> String {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use sha2::Digest;
    URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(pubkey))
}

/// Build the `register` message (pure, so tests can verify the sig).
pub(crate) fn register_message(
    identity: &Identity,
    alias: &str,
    device_type: &str,
    nonce: &str,
    ts: i64,
) -> anyhow::Result<Value> {
    let device_id = identity.device_id();
    let pubkey = STANDARD.encode(identity.public_key_bytes());
    let sig_msg = format!("{nonce}|{device_id}|{alias}|{ts}");
    let sig = STANDARD.encode(identity.sign_message(sig_msg.as_bytes())?);
    Ok(json!({
        "type": "register",
        "device_id": device_id,
        "pubkey": pubkey,
        "alias": alias,
        "device_type": device_type,
        "version": "1.0",
        "caps": register_caps(),
        "ts": ts,
        "sig": sig,
    }))
}

fn msg_type(v: &Value) -> &str {
    v.get("type").and_then(Value::as_str).unwrap_or("")
}

/// Bail on a server `{"type":"error",…}` message, if that is what `v` is.
fn check_error(v: &Value) -> anyhow::Result<()> {
    if msg_type(v) == "error" {
        let code = v
            .get("code")
            .map(|c| c.to_string())
            .unwrap_or_else(|| "unknown".to_string());
        let message = v
            .get("message")
            .or_else(|| v.get("error"))
            .and_then(Value::as_str)
            .unwrap_or("signaling error");
        anyhow::bail!("signaling error {code}: {message}");
    }
    Ok(())
}

pub(crate) fn wan_debug() -> bool {
    static DEBUG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DEBUG.get_or_init(|| std::env::var("ET_DEBUG_WAN").map(|v| v == "1").unwrap_or(false))
}

/// Signaling WebSocket client: handshake, room, then relay.
pub(crate) struct SignalingClient {
    writer: WsWriter,
    reader: WsReader,
    own_device_id: String,
    room_id_hex: Option<String>,
    peer_device_id: Option<String>,
    pending_relays: VecDeque<Vec<u8>>,
}

impl SignalingClient {
    /// Connect, answer the challenge, and await `registered`.
    /// `signaling_url` is the full WS endpoint (see module docs).
    pub(crate) async fn connect_and_register(
        signaling_url: &str,
        identity: &Identity,
        alias: &str,
        device_type: &str,
        cancel: &CancelToken,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(!signaling_url.is_empty(), "signaling url is empty");
        check_cancelled(cancel)?;
        let mut connect_fut = Box::pin(tokio_tungstenite::connect_async(signaling_url));
        let (ws, _resp) = loop {
            tokio::select! {
                res = connect_fut.as_mut() => {
                    break res.with_context(|| format!("connecting to signaling {signaling_url}"))?
                }
                _ = tokio::time::sleep(WAIT_POLL) => check_cancelled(cancel)?,
            }
        };
        let (writer, reader) = ws.split();
        let mut client = Self {
            writer,
            reader,
            own_device_id: identity.device_id(),
            room_id_hex: None,
            peer_device_id: None,
            pending_relays: VecDeque::new(),
        };
        let challenge = client.wait_for_type("challenge", cancel).await?;
        let nonce = match challenge.get("nonce") {
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
            None => anyhow::bail!("signaling challenge missing nonce"),
        };
        let register = register_message(identity, alias, device_type, &nonce, now_unix())?;
        client.send_json(&register, cancel).await?;
        client.wait_for_type("registered", cancel).await?;
        Ok(client)
    }

    /// Peer device_id learned from room/relay messages so far, if any.
    pub(crate) fn peer_device_id(&self) -> Option<&str> {
        self.peer_device_id.as_deref()
    }

    /// Record a peer device_id learned from a relay payload body
    /// (the `0x00` hello announcement), ignoring our own id.
    pub(crate) fn note_peer_device_id(&mut self, device_id: &str) {
        if !device_id.is_empty() && device_id != self.own_device_id {
            self.peer_device_id = Some(device_id.to_string());
        }
    }

    /// Create the room and wait until the peer joins it.
    pub(crate) async fn create_room(
        &mut self,
        room_id_hex: &str,
        cancel: &CancelToken,
    ) -> anyhow::Result<()> {
        self.enter_room("create-room", room_id_hex, cancel).await
    }

    /// Join the room and wait until the host is present (`room-peer-joined`).
    pub(crate) async fn join_room(
        &mut self,
        room_id_hex: &str,
        cancel: &CancelToken,
    ) -> anyhow::Result<()> {
        self.enter_room("join-room", room_id_hex, cancel).await
    }

    async fn enter_room(
        &mut self,
        kind: &str,
        room_id_hex: &str,
        cancel: &CancelToken,
    ) -> anyhow::Result<()> {
        self.room_id_hex = Some(room_id_hex.to_string());
        let msg = json!({ "type": kind, "room_id": room_id_hex });
        self.send_json(&msg, cancel).await?;
        self.wait_for_type("room-peer-joined", cancel).await?;
        Ok(())
    }

    /// Look up a peer's raw Ed25519 pubkey by `device_id` via
    /// signaling presence (`lookup` → `presence`). Returns `None`
    /// when the peer is unknown/offline (no pubkey published).
    /// The pubkey is *verified* against the device_id
    /// (`device_id == b64url(sha256(pubkey))`), binding it to the
    /// PAKE-authenticated routing identity the direct transport
    /// dials by (docs/15); a server substituting a pubkey therefore
    /// cannot silently redirect the direct connection.
    #[cfg(feature = "direct-iroh")]
    pub(crate) async fn lookup_pubkey(
        &mut self,
        device_id: &str,
        cancel: &CancelToken,
    ) -> anyhow::Result<Option<[u8; 32]>> {
        let msg = json!({ "type": "lookup", "device_id": device_id });
        self.send_json(&msg, cancel).await?;
        let v = self.wait_for_type("presence", cancel).await?;
        let Some(s) = v.get("pubkey").and_then(Value::as_str) else {
            return Ok(None);
        };
        let bytes = STANDARD
            .decode(s)
            .context("presence pubkey is not standard base64")?;
        let pubkey: [u8; 32] = bytes
            .as_slice()
            .try_into()
            .map_err(|_| anyhow::anyhow!("presence pubkey is not 32 bytes"))?;
        anyhow::ensure!(
            device_id_for_pubkey(&pubkey) == device_id,
            "presence pubkey does not match peer device_id"
        );
        Ok(Some(pubkey))
    }

    /// Send one opaque relay payload to the room peer.
    pub(crate) async fn send_relay_payload(
        &mut self,
        payload: &[u8],
        cancel: &CancelToken,
    ) -> anyhow::Result<()> {
        check_cancelled(cancel)?;
        let room_id = self
            .room_id_hex
            .clone()
            .ok_or_else(|| anyhow::anyhow!("signaling relay before room entry"))?;
        let msg = json!({
            "type": "relay",
            "room_id": room_id,
            "data": STANDARD.encode(payload),
        });
        self.send_json(&msg, cancel).await
    }

    /// Receive the next relay payload (buffered ones first), capturing
    /// the sender's device_id from the relay `from` field when present.
    pub(crate) async fn recv_relay_payload(
        &mut self,
        cancel: &CancelToken,
    ) -> anyhow::Result<Vec<u8>> {
        loop {
            if let Some(payload) = self.pending_relays.pop_front() {
                return Ok(payload);
            }
            check_cancelled(cancel)?;
            let v = self.next_json(cancel).await?;
            if msg_type(&v) == "relay" {
                self.capture_peer(&v);
                return Self::decode_relay_data(&v);
            }
            check_error(&v)?;
            self.capture_peer(&v);
            // Other control messages (late room notifications etc.) are skipped.
        }
    }

    /// Hand the WebSocket to a background pump and return the tunnel
    /// stream over bounded relay channels. Relay payloads buffered
    /// during the handshake are delivered to the tunnel first. The
    /// pump exits when the tunnel is dropped (channels close); abort
    /// the returned handle to force it down.
    pub(crate) fn into_tunnel(
        mut self,
        send_key: [u8; 32],
        recv_key: [u8; 32],
    ) -> (TunnelStream, tokio::task::JoinHandle<()>) {
        let (out_tx, mut out_rx) = mpsc::channel::<Vec<u8>>(RELAY_CHANNEL_CAPACITY);
        let (in_tx, in_rx) = mpsc::channel::<Vec<u8>>(RELAY_CHANNEL_CAPACITY);
        let room_id_hex = self.room_id_hex.clone().unwrap_or_default();
        let preset = std::mem::take(&mut self.pending_relays);
        let mut writer = self.writer;
        let mut reader = self.reader;
        let pump = tokio::spawn(async move {
            // Fused futures are retained across select iterations and
            // only recreated after they complete: dropping a fresh
            // `next()`/`recv()` future on every loop could lose a
            // partially-read WebSocket message.
            let mut read_fut = Some(Box::pin(reader.next()).fuse());
            let mut recreate_read = false;
            loop {
                if recreate_read {
                    drop(read_fut.take());
                    read_fut = Some(Box::pin(reader.next()).fuse());
                    recreate_read = false;
                }
                // `out_rx.recv()` is cancel-safe to recreate each
                // iteration (tokio mpsc), unlike the WS `next()` above.
                tokio::select! {
                    biased;
                    out = out_rx.recv() => {
                        let Some(payload) = out else { break };
                        let msg = json!({
                            "type": "relay",
                            "room_id": room_id_hex,
                            "data": STANDARD.encode(&payload),
                        });
                        if writer.send(Message::text(msg.to_string())).await.is_err() {
                            if wan_debug() {
                                eprintln!("[wan-debug] pump: ws write failed");
                            }
                            break;
                        }
                    }
                    incoming = read_fut.as_mut().expect("read future present") => {
                        recreate_read = true;
                        let Some(Ok(message)) = incoming else {
                            if wan_debug() {
                                eprintln!("[wan-debug] pump: ws upstream ended");
                            }
                            break;
                        };
                        match message {
                            Message::Text(text) => {
                                let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                                if msg_type(&v) == "relay" {
                                    let Ok(payload) = Self::decode_relay_data(&v) else { continue };
                                    if in_tx.send(payload).await.is_err() {
                                        if wan_debug() {
                                            eprintln!("[wan-debug] pump: tunnel rx dropped");
                                        }
                                        break;
                                    }
                                } else if msg_type(&v) == "room-peer-left" {
                                    // Peer vanished: feed the tunnel-close
                                    // sentinel (0x04) so reads EOF instead
                                    // of hanging forever.
                                    let _ = in_tx.send(vec![0x04]).await;
                                    break;
                                } else if msg_type(&v) == "error" {
                                    if wan_debug() {
                                        eprintln!("[wan-debug] pump: server error frame: {v}");
                                    }
                                    break;
                                }
                                // Other control messages post-handshake are ignored
                                // (a 0x04 close arrives as relay data, handled by the tunnel).
                            }
                            Message::Ping(data) => {
                                let _ = writer.send(Message::Pong(data)).await;
                            }
                            Message::Close(_) => break,
                            _ => continue,
                        }
                    }
                }
            }
        });
        let tunnel = TunnelStream::with_preset_inbound(send_key, recv_key, out_tx, in_rx, preset);
        (tunnel, pump)
    }

    async fn send_json(&mut self, v: &Value, cancel: &CancelToken) -> anyhow::Result<()> {
        check_cancelled(cancel)?;
        self.writer
            .send(Message::text(v.to_string()))
            .await
            .context("sending signaling message")?;
        Ok(())
    }

    /// Next parsed text message; binary/close/error frames are errors,
    /// ping is answered with pong, cancel is polled every ~100 ms.
    async fn next_json(&mut self, cancel: &CancelToken) -> anyhow::Result<Value> {
        // Retain one fused `next()` future across the cancel polls
        // instead of timing out (dropping) a fresh one every 100 ms.
        let mut next_fut = Some(Box::pin(self.reader.next()).fuse());
        let mut recreate = false;
        loop {
            if recreate {
                drop(next_fut.take());
                next_fut = Some(Box::pin(self.reader.next()).fuse());
                recreate = false;
            }
            check_cancelled(cancel)?;
            tokio::select! {
                msg = next_fut.as_mut().expect("next future present") => {
                    recreate = true;
                    match msg {
                        Some(Ok(Message::Text(text))) => {
                            return serde_json::from_str::<Value>(&text)
                                .context("parsing signaling message");
                        }
                        Some(Ok(Message::Ping(data))) => {
                            let _ = self.writer.send(Message::Pong(data)).await;
                            continue;
                        }
                        Some(Ok(Message::Binary(_))) => {
                            anyhow::bail!("signaling: unexpected binary frame (text JSON expected)")
                        }
                        Some(Ok(Message::Close(_))) | None => {
                            anyhow::bail!("signaling connection closed by server")
                        }
                        Some(Ok(_)) => continue,
                        Some(Err(e)) => {
                            return Err(e).context("reading from signaling websocket");
                        }
                    }
                }
                _ = tokio::time::sleep(WAIT_POLL) => continue,
            }
        }
    }

    /// Wait for a message `type`, buffering any relay payloads and
    /// capturing peer identity from everything seen along the way.
    async fn wait_for_type(&mut self, ty: &str, cancel: &CancelToken) -> anyhow::Result<Value> {
        loop {
            let v = self.next_json(cancel).await?;
            if msg_type(&v) == "relay" {
                self.capture_peer(&v);
                let payload = Self::decode_relay_data(&v)?;
                self.pending_relays.push_back(payload);
                continue;
            }
            self.capture_peer(&v);
            if msg_type(&v) == ty {
                return Ok(v);
            }
            check_error(&v)?;
            // Registered/room-created/etc. acknowledgements are skipped
            // while waiting for the type we actually need.
        }
    }

    fn decode_relay_data(v: &Value) -> anyhow::Result<Vec<u8>> {
        let data = v
            .get("data")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("signaling relay missing string data"))?;
        STANDARD
            .decode(data.trim())
            .context("signaling relay data is not standard base64")
    }

    /// Learn the peer device_id from any top-level/nested field the
    /// server uses (`peer_device_id`, `from`, `device_id`,
    /// `sender_device_id`, `peer_id`, or `peer.device_id`/`peer.id`),
    /// ignoring our own id.
    fn capture_peer(&mut self, v: &Value) {
        let mut candidates: Vec<&str> = Vec::new();
        for field in [
            "peer_device_id",
            "from",
            "device_id",
            "sender_device_id",
            "peer_id",
        ] {
            if let Some(s) = v.get(field).and_then(Value::as_str) {
                candidates.push(s);
            }
        }
        if let Some(peer) = v.get("peer") {
            for field in ["device_id", "id", "peer_device_id"] {
                if let Some(s) = peer.get(field).and_then(Value::as_str) {
                    candidates.push(s);
                }
            }
        }
        for candidate in candidates {
            if !candidate.is_empty() && candidate != self.own_device_id {
                self.peer_device_id = Some(candidate.to_string());
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};

    #[cfg(feature = "direct-iroh")]
    #[test]
    fn device_id_for_pubkey_matches_identity() {
        let dir = std::env::temp_dir().join(format!("et-signaling-did-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let identity = Identity::load_or_create(&dir).unwrap();
        assert_eq!(
            device_id_for_pubkey(&identity.public_key_bytes()),
            identity.device_id()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn register_message_signature_verifies() {
        let dir = std::env::temp_dir().join(format!("et-signaling-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let identity = Identity::load_or_create(&dir).unwrap();

        let msg = register_message(&identity, "Tester", "desktop", "nonce-abc", 1_700_000_000)
            .expect("register message");
        assert_eq!(msg["type"], "register");
        assert_eq!(msg["device_id"], identity.device_id());
        assert_eq!(msg["alias"], "Tester");
        assert_eq!(msg["device_type"], "desktop");
        assert_eq!(msg["version"], "1.0");
        let expected_caps: Vec<&str> = if cfg!(feature = "direct-iroh") {
            vec!["wan-tunnel", "wan-p2p"]
        } else {
            vec!["wan-tunnel"]
        };
        assert_eq!(msg["caps"], json!(expected_caps));
        assert_eq!(msg["ts"], 1_700_000_000);

        let pubkey_b64 = msg["pubkey"].as_str().unwrap();
        let pubkey = STANDARD.decode(pubkey_b64).unwrap();
        assert_eq!(pubkey, identity.public_key_bytes());
        let verifying = VerifyingKey::from_bytes(
            <&[u8; 32]>::try_from(pubkey.as_slice()).expect("32-byte pubkey"),
        )
        .expect("verifying key");
        let sig_bytes = STANDARD.decode(msg["sig"].as_str().unwrap()).unwrap();
        let sig = Signature::from_bytes(<&[u8; 64]>::try_from(sig_bytes.as_slice()).unwrap());
        let signed = format!("nonce-abc|{}|Tester|1700000000", identity.device_id());
        verifying
            .verify(signed.as_bytes(), &sig)
            .expect("register signature must verify over nonce|device_id|alias|ts");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
