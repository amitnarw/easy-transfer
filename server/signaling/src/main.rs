//! P3 signaling server v1 (docs/14, decision D5): axum WebSocket at
//! `GET /v1/ws`, in-memory presence + 2-member rooms (or, when
//! `create-room` carries `"swarm": true`, up-to-8-member swarm rooms),
//! Ed25519-signed registration. Relayed `data` is opaque (E2E tunnel
//! ciphertext later); file bytes / tunnel framing are never
//! interpreted here.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use axum::routing::get;
use axum::{Json, Router};
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;

const MAX_FRAME_BYTES: usize = 1_048_576;
const ROOM_TTL: Duration = Duration::from_secs(600);
/// Default (non-swarm) rooms: the original 2-member pairing room.
const MAX_DEFAULT_ROOM_MEMBERS: usize = 2;
/// Swarm rooms (`create-room` with `"swarm": true`): up to 8 members
/// (1 source + up to 7 receivers in the current swarm design).
const MAX_SWARM_ROOM_MEMBERS: usize = 8;
const REGISTER_TS_WINDOW_S: i64 = 300;
const SERVER_VERSION: &str = "1.0";
const TURN_TTL_S: u64 = 3600;
const MAX_ROOM_ID_CHARS: usize = 128;
const RATE_BURST: f64 = 20.0;
const RATE_PER_SEC: f64 = 20.0;
/// Relay (tunnel data plane) gets a generous separate bucket: at
/// 32 KiB frames, 50000 msg/s ≈ 1.6 GB/s per connection — an abuse
/// ceiling only, far above any real tunnel throughput (loopback
/// release builds hit ~200+ MB/s through the relay).
const RELAY_BURST: f64 = 50000.0;
const RELAY_PER_SEC: f64 = 50000.0;

static NEXT_CONN_ID: AtomicU64 = AtomicU64::new(1);

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

#[derive(Clone, Default)]
struct AppState {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    presence: RwLock<HashMap<String, PresenceRecord>>,
    rooms: RwLock<HashMap<String, Room>>,
}

struct PresenceRecord {
    alias: String,
    device_type: Option<String>,
    pubkey_b64: String,
    last_seen: i64,
    conn_id: u64,
    online_tx: Option<mpsc::UnboundedSender<Message>>,
}

struct Room {
    members: Vec<String>,
    expires_at: Instant,
    /// True only when created with `"swarm": true`. Default rooms keep
    /// the original 2-member semantics exactly.
    swarm: bool,
}

impl Room {
    fn expired(&self) -> bool {
        Instant::now() >= self.expires_at
    }

    fn max_members(&self) -> usize {
        if self.swarm {
            MAX_SWARM_ROOM_MEMBERS
        } else {
            MAX_DEFAULT_ROOM_MEMBERS
        }
    }
}

fn read_lock<T>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(|e| e.into_inner())
}

fn write_lock<T>(lock: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------------------
// Wire helpers
// ---------------------------------------------------------------------------

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn derive_device_id(pubkey: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(pubkey))
}

fn canonical_register_message(nonce: &str, device_id: &str, alias: &str, ts: i64) -> String {
    format!("{nonce}|{device_id}|{alias}|{ts}")
}

fn random_nonce_b64() -> String {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).expect("getrandom");
    STANDARD.encode(buf)
}

fn send_json(tx: &mpsc::UnboundedSender<Message>, value: &Value) {
    let _ = tx.send(Message::Text(value.to_string().into()));
}

fn send_error(tx: &mpsc::UnboundedSender<Message>, code: &str, message: &str) {
    eprintln!("[signaling] send_error {code}: {message}");
    send_json(
        tx,
        &json!({"v": 1, "type": "error", "code": code, "message": message}),
    );
}

/// Simple per-connection token bucket: burst `RATE_BURST`, refill
/// `RATE_PER_SEC` tokens/s. Exceeding it -> `rate_limited` + close.
struct TokenBucket {
    tokens: f64,
    last: Instant,
    capacity: f64,
    refill_per_sec: f64,
}

impl TokenBucket {
    fn new() -> Self {
        Self::with_limits(RATE_BURST, RATE_PER_SEC)
    }

    fn with_limits(capacity: f64, refill_per_sec: f64) -> Self {
        Self {
            tokens: capacity,
            last: Instant::now(),
            capacity,
            refill_per_sec,
        }
    }

    fn try_acquire(&mut self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.refill_per_sec).min(self.capacity);
        self.last = now;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

#[derive(Clone)]
struct RegisterInfo {
    device_id: String,
    alias: String,
    device_type: Option<String>,
    pubkey_b64: String,
}

/// Verify a `register` message. Every failure maps to `bad_signature`.
fn validate_register(value: &Value, nonce: &str, now: i64) -> Result<RegisterInfo, String> {
    let bad = |msg: &str| msg.to_string();
    let device_id = value
        .get("device_id")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("register: missing device_id"))?;
    let pubkey_b64 = value
        .get("pubkey")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("register: missing pubkey"))?;
    let alias = value
        .get("alias")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("register: missing alias"))?;
    let sig_b64 = value
        .get("sig")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("register: missing sig"))?;
    let ts = value
        .get("ts")
        .and_then(Value::as_i64)
        .ok_or_else(|| bad("register: missing/invalid ts"))?;
    let device_type = value
        .get("device_type")
        .and_then(Value::as_str)
        .map(str::to_string);

    let pubkey = STANDARD
        .decode(pubkey_b64)
        .map_err(|_| bad("register: pubkey is not standard base64"))?;
    if pubkey.len() != 32 {
        return Err(bad("register: pubkey must decode to 32 bytes"));
    }
    let pubkey: [u8; 32] = pubkey.as_slice().try_into().unwrap();

    if derive_device_id(&pubkey) != device_id {
        return Err(bad("register: device_id does not match pubkey"));
    }

    let skew_ok = now
        .checked_sub(ts)
        .and_then(|d| d.checked_abs())
        .map(|d| d <= REGISTER_TS_WINDOW_S)
        .unwrap_or(false);
    if !skew_ok {
        return Err(bad("register: ts outside +-300s window"));
    }

    let sig_bytes = STANDARD
        .decode(sig_b64)
        .map_err(|_| bad("register: sig is not standard base64"))?;
    if sig_bytes.len() != 64 {
        return Err(bad("register: sig must decode to 64 bytes"));
    }
    let sig_arr: [u8; 64] = sig_bytes.as_slice().try_into().unwrap();
    let signature = Signature::from_bytes(&sig_arr);
    let verifying_key =
        VerifyingKey::from_bytes(&pubkey).map_err(|_| bad("register: invalid ed25519 pubkey"))?;
    let canonical = canonical_register_message(nonce, device_id, alias, ts);
    verifying_key
        .verify(canonical.as_bytes(), &signature)
        .map_err(|_| bad("register: signature verification failed"))?;

    Ok(RegisterInfo {
        device_id: device_id.to_string(),
        alias: alias.to_string(),
        device_type,
        pubkey_b64: STANDARD.encode(pubkey),
    })
}

fn touch(state: &AppState, device_id: &str, conn_id: u64) {
    let mut map = write_lock(&state.inner.presence);
    if let Some(rec) = map.get_mut(device_id) {
        if rec.conn_id == conn_id {
            rec.last_seen = now_unix();
        }
    }
}

fn valid_room_id(value: &Value) -> Option<String> {
    let room_id = value.get("room_id").and_then(Value::as_str)?;
    let chars = room_id.chars().count();
    if chars == 0 || chars > MAX_ROOM_ID_CHARS {
        return None;
    }
    Some(room_id.to_string())
}

fn purge_room_if_expired(state: &AppState, room_id: &str) -> bool {
    let mut rooms = write_lock(&state.inner.rooms);
    match rooms.get(room_id) {
        Some(room) if room.expired() => {
            rooms.remove(room_id);
            true
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// REST
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct Health {
    ok: bool,
    service: &'static str,
}

async fn health() -> Json<Health> {
    Json(Health {
        ok: true,
        service: "easy-transfer-signaling (P3 placeholder)",
    })
}

#[derive(Serialize)]
struct Info {
    signaling_version: &'static str,
    turn_mode: &'static str,
    caps: [&'static str; 2],
}

async fn info() -> Json<Info> {
    Json(Info {
        signaling_version: SERVER_VERSION,
        turn_mode: "none",
        caps: ["rooms", "presence"],
    })
}

// ---------------------------------------------------------------------------
// WebSocket
// ---------------------------------------------------------------------------

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    ws.max_message_size(1024 * 1024)
        .on_upgrade(move |socket| handle_socket(socket, state))
}

fn app_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/v1/info", get(info))
        .route("/v1/ws", get(ws_handler))
        .with_state(state)
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let conn_id = NEXT_CONN_ID.fetch_add(1, Ordering::Relaxed);
    let nonce = random_nonce_b64();

    let (tx, mut rx) = mpsc::unbounded_channel::<Message>();
    send_json(&tx, &json!({"v": 1, "type": "challenge", "nonce": nonce}));

    let (mut sink, mut stream) = socket.split();
    let writer = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if sink.send(msg).await.is_err() {
                break;
            }
        }
        let _ = sink.send(Message::Close(None)).await;
        let _ = sink.flush().await;
    });

    let mut registered: Option<RegisterInfo> = None;
    let mut current_room: Option<String> = None;
    let mut bucket = TokenBucket::new();
    let mut relay_bucket = TokenBucket::with_limits(RELAY_BURST, RELAY_PER_SEC);

    while let Some(next) = stream.next().await {
        let msg = match next {
            Ok(m) => m,
            Err(_) => break,
        };
        match msg {
            Message::Text(text) => {
                if text.len() > MAX_FRAME_BYTES {
                    send_error(
                        &tx,
                        "bad_request",
                        &format!("frame exceeds {MAX_FRAME_BYTES} bytes"),
                    );
                    continue;
                }
                let value: Value = match serde_json::from_str(&text) {
                    Ok(v) => v,
                    Err(_) => {
                        send_error(&tx, "bad_request", "invalid JSON");
                        continue;
                    }
                };
                let typ = value.get("type").and_then(Value::as_str).unwrap_or("");
                let bucket = if typ == "relay" {
                    &mut relay_bucket
                } else {
                    &mut bucket
                };
                if !bucket.try_acquire(Instant::now()) {
                    send_error(&tx, "rate_limited", "too many messages");
                    break;
                }

                if typ == "register" {
                    if registered.is_some() {
                        send_error(
                            &tx,
                            "already_registered",
                            "device already registered on this connection",
                        );
                        continue;
                    }
                    match validate_register(&value, &nonce, now_unix()) {
                        Ok(info) => {
                            {
                                let mut map = write_lock(&state.inner.presence);
                                map.insert(
                                    info.device_id.clone(),
                                    PresenceRecord {
                                        alias: info.alias.clone(),
                                        device_type: info.device_type.clone(),
                                        pubkey_b64: info.pubkey_b64.clone(),
                                        last_seen: now_unix(),
                                        conn_id,
                                        online_tx: Some(tx.clone()),
                                    },
                                );
                            }
                            registered = Some(info);
                            send_json(
                                &tx,
                                &json!({
                                    "v": 1,
                                    "type": "registered",
                                    "server_version": SERVER_VERSION,
                                    "turn_ttl_s": TURN_TTL_S,
                                }),
                            );
                        }
                        Err(e) => {
                            send_error(&tx, "bad_signature", &e);
                            break;
                        }
                    }
                    continue;
                }

                let Some(info) = &registered else {
                    send_error(
                        &tx,
                        "unauthorized",
                        "register required before other messages",
                    );
                    continue;
                };
                let device_id = info.device_id.clone();
                touch(&state, &device_id, conn_id);

                match typ {
                    "ping" => {
                        send_json(&tx, &json!({"v": 1, "type": "pong"}));
                    }
                    "lookup" => {
                        let Some(target) = value.get("device_id").and_then(Value::as_str) else {
                            send_error(&tx, "bad_request", "lookup requires device_id");
                            continue;
                        };
                        let id = value.get("id").cloned().unwrap_or(Value::Null);
                        struct Snap {
                            online: bool,
                            alias: Option<String>,
                            device_type: Option<String>,
                            pubkey: Option<String>,
                            last_seen: i64,
                        }
                        let snap = {
                            let map = read_lock(&state.inner.presence);
                            match map.get(target) {
                                Some(rec) if rec.online_tx.is_some() => Snap {
                                    online: true,
                                    alias: Some(rec.alias.clone()),
                                    device_type: rec.device_type.clone(),
                                    pubkey: Some(rec.pubkey_b64.clone()),
                                    last_seen: rec.last_seen,
                                },
                                Some(rec) => Snap {
                                    online: false,
                                    alias: None,
                                    device_type: None,
                                    pubkey: None,
                                    last_seen: rec.last_seen,
                                },
                                None => Snap {
                                    online: false,
                                    alias: None,
                                    device_type: None,
                                    pubkey: None,
                                    last_seen: 0,
                                },
                            }
                        };
                        send_json(
                            &tx,
                            &json!({
                                "v": 1,
                                "id": id,
                                "type": "presence",
                                "device_id": target,
                                "online": snap.online,
                                "alias": snap.alias,
                                "device_type": snap.device_type,
                                "pubkey": snap.pubkey,
                                "last_seen": snap.last_seen,
                            }),
                        );
                    }
                    "create-room" => {
                        let Some(room_id) = valid_room_id(&value) else {
                            send_error(
                                &tx,
                                "bad_request",
                                "create-room requires room_id (<=128 chars)",
                            );
                            continue;
                        };
                        if current_room.is_some() {
                            send_error(
                                &tx,
                                "already_in_room",
                                "already in a room on this connection",
                            );
                            continue;
                        }
                        // Optional swarm flag: absent/false == default
                        // 2-member room (unchanged wire behaviour);
                        // only JSON true opts into the 8-member room.
                        let swarm = value
                            .get("swarm")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        purge_room_if_expired(&state, &room_id);
                        let created = {
                            let mut rooms = write_lock(&state.inner.rooms);
                            if rooms.contains_key(&room_id) {
                                false
                            } else {
                                rooms.insert(
                                    room_id.clone(),
                                    Room {
                                        members: vec![device_id.clone()],
                                        expires_at: Instant::now() + ROOM_TTL,
                                        swarm,
                                    },
                                );
                                true
                            }
                        };
                        if created {
                            current_room = Some(room_id.clone());
                            send_json(
                                &tx,
                                &json!({"v": 1, "type": "room-created", "room_id": room_id}),
                            );
                        } else {
                            send_error(&tx, "room_exists", "room_id already exists");
                        }
                    }
                    "join-room" => {
                        let Some(room_id) = valid_room_id(&value) else {
                            send_error(
                                &tx,
                                "bad_request",
                                "join-room requires room_id (<=128 chars)",
                            );
                            continue;
                        };
                        if current_room.is_some() {
                            send_error(
                                &tx,
                                "already_in_room",
                                "already in a room on this connection",
                            );
                            continue;
                        }
                        purge_room_if_expired(&state, &room_id);
                        enum JoinOutcome {
                            Ok(Vec<String>),
                            NotFound,
                            Full(usize),
                            AlreadyMember,
                        }
                        let outcome = {
                            let mut rooms = write_lock(&state.inner.rooms);
                            match rooms.get_mut(&room_id) {
                                None => JoinOutcome::NotFound,
                                Some(room) => {
                                    if room.members.contains(&device_id) {
                                        JoinOutcome::AlreadyMember
                                    } else if room.members.len() >= room.max_members() {
                                        JoinOutcome::Full(room.max_members())
                                    } else {
                                        room.members.push(device_id.clone());
                                        JoinOutcome::Ok(room.members.clone())
                                    }
                                }
                            }
                        };
                        match outcome {
                            JoinOutcome::Ok(members) => {
                                current_room = Some(room_id.clone());
                                let peer_id =
                                    members.iter().find(|m| *m != &device_id).cloned();
                                send_json(
                                    &tx,
                                    &json!({"v": 1, "type": "room-peer-joined", "room_id": room_id, "peer_device_id": peer_id}),
                                );
                                for member in members.iter().filter(|m| *m != &device_id) {
                                    let peer_tx = {
                                        let map = read_lock(&state.inner.presence);
                                        map.get(member).and_then(|r| r.online_tx.clone())
                                    };
                                    if let Some(peer_tx) = peer_tx {
                                        send_json(
                                            &peer_tx,
                                            &json!({"v": 1, "type": "room-peer-joined", "room_id": room_id, "peer_device_id": device_id.clone()}),
                                        );
                                    }
                                }
                            }
                            JoinOutcome::NotFound => {
                                send_error(&tx, "room_not_found", "room not found");
                            }
                            JoinOutcome::Full(max_members) => {
                                // Default rooms: exact legacy text
                                // "room already has 2 members".
                                send_error(
                                    &tx,
                                    "room_full",
                                    &format!("room already has {max_members} members"),
                                );
                            }
                            JoinOutcome::AlreadyMember => {
                                send_error(&tx, "already_in_room", "already a member of this room");
                            }
                        }
                    }
                    "relay" => {
                        let Some(room_id) = value
                            .get("room_id")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                        else {
                            send_error(&tx, "bad_request", "relay requires room_id");
                            continue;
                        };
                        let Some(data) = value
                            .get("data")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                        else {
                            send_error(&tx, "bad_request", "relay requires data");
                            continue;
                        };
                        // Optional unicast target. Absent/null == legacy
                        // behaviour (see RelayOutcome::Recipients).
                        let to_target: Option<String> = match value.get("to") {
                            None | Some(Value::Null) => None,
                            Some(v) => match v.as_str() {
                                Some(s) => Some(s.to_string()),
                                None => {
                                    send_error(
                                        &tx,
                                        "bad_request",
                                        "relay to must be a device_id string",
                                    );
                                    continue;
                                }
                            },
                        };
                        if current_room.as_deref() != Some(room_id.as_str()) {
                            send_error(&tx, "not_in_room", "sender is not in this room");
                            continue;
                        }
                        purge_room_if_expired(&state, &room_id);
                        // Recipient choice (documented):
                        // - `to` present: unicast to that member only.
                        //   Unknown, non-member, or self target ->
                        //   `no_such_member` (relay targets another member).
                        // - `to` absent: broadcast to ALL other members.
                        //   For a default 2-member room that set is the
                        //   sole other member, i.e. exactly the legacy
                        //   "first other member" behaviour; for swarm
                        //   rooms it is a true broadcast (e.g. meta /
                        //   bitmap dissemination).
                        enum RelayOutcome {
                            Recipients(Vec<String>),
                            NoPeer,
                            NoSuchMember,
                            NotInRoom,
                        }
                        let outcome = {
                            let rooms = read_lock(&state.inner.rooms);
                            match rooms.get(&room_id) {
                                Some(room) if room.members.contains(&device_id) => {
                                    match &to_target {
                                        Some(target) => {
                                            if target != &device_id
                                                && room.members.contains(target)
                                            {
                                                RelayOutcome::Recipients(vec![target.clone()])
                                            } else {
                                                RelayOutcome::NoSuchMember
                                            }
                                        }
                                        None => {
                                            let recipients: Vec<String> = room
                                                .members
                                                .iter()
                                                .filter(|m| *m != &device_id)
                                                .cloned()
                                                .collect();
                                            if recipients.is_empty() {
                                                RelayOutcome::NoPeer
                                            } else {
                                                RelayOutcome::Recipients(recipients)
                                            }
                                        }
                                    }
                                }
                                _ => RelayOutcome::NotInRoom,
                            }
                        };
                        match outcome {
                            RelayOutcome::Recipients(recipients) => {
                                let mut delivered = false;
                                for peer in &recipients {
                                    let peer_tx = {
                                        let map = read_lock(&state.inner.presence);
                                        map.get(peer).and_then(|r| r.online_tx.clone())
                                    };
                                    if let Some(peer_tx) = peer_tx {
                                        send_json(
                                            &peer_tx,
                                            &json!({
                                                "v": 1,
                                                "type": "relay",
                                                "room_id": room_id,
                                                "from": device_id,
                                                "data": data,
                                            }),
                                        );
                                        delivered = true;
                                    }
                                }
                                if !delivered {
                                    send_error(&tx, "peer_not_found", "peer is not connected");
                                }
                            }
                            RelayOutcome::NoPeer => {
                                send_error(&tx, "peer_not_found", "no peer in room");
                            }
                            RelayOutcome::NoSuchMember => {
                                send_error(
                                    &tx,
                                    "no_such_member",
                                    "relay target is not a member of this room",
                                );
                            }
                            RelayOutcome::NotInRoom => {
                                send_error(&tx, "not_in_room", "sender is not in this room");
                            }
                        }
                    }
                    _ => {
                        send_error(&tx, "bad_request", "unknown message type");
                    }
                }
            }
            Message::Ping(payload) => {
                let _ = tx.send(Message::Pong(payload));
            }
            Message::Pong(_) => {}
            Message::Binary(_) => {
                send_error(
                    &tx,
                    "bad_request",
                    "binary frames not supported; send JSON text",
                );
            }
            Message::Close(_) => break,
        }
    }

    eprintln!(
        "[signaling] conn {conn_id} closing registered={:?}",
        registered.as_ref().map(|r| r.device_id.as_str())
    );
    // Cleanup: mark offline, update room, notify remaining members.
    // Default rooms: legacy behaviour — the room is destroyed when a
    // member leaves. Swarm rooms: only the departing member is removed
    // (an empty swarm room is then deleted), so e.g. a source leaving
    // after seeding does not destroy receivers' ability to exchange
    // chunks with each other.
    if let Some(info) = &registered {
        {
            let mut map = write_lock(&state.inner.presence);
            if let Some(rec) = map.get_mut(&info.device_id) {
                if rec.conn_id == conn_id {
                    rec.online_tx = None;
                    rec.last_seen = now_unix();
                }
            }
        }
        if let Some(room_id) = &current_room {
            let others: Vec<String> = {
                let mut rooms = write_lock(&state.inner.rooms);
                let mut remove_room = false;
                let mut others = Vec::new();
                if let Some(room) = rooms.get_mut(room_id) {
                    if room.members.contains(&info.device_id) {
                        others = room
                            .members
                            .iter()
                            .filter(|m| *m != &info.device_id)
                            .cloned()
                            .collect();
                        if room.swarm {
                            room.members.retain(|m| m != &info.device_id);
                            remove_room = room.members.is_empty();
                        } else {
                            remove_room = true;
                        }
                    }
                }
                if remove_room {
                    rooms.remove(room_id);
                }
                others
            };
            for other in others {
                let peer_tx = {
                    let map = read_lock(&state.inner.presence);
                    map.get(&other).and_then(|r| r.online_tx.clone())
                };
                if let Some(peer_tx) = peer_tx {
                    send_json(
                        &peer_tx,
                        &json!({"v": 1, "type": "room-peer-left", "room_id": room_id}),
                    );
                }
            }
        }
    }

    drop(tx);
    let _ = writer.await;
}

#[tokio::main]
async fn main() {
    let app = app_router(AppState::default());
    let port = std::env::var("PORT").unwrap_or_else(|_| "8787".into());
    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}"))
        .await
        .expect("bind signaling port");
    axum::serve(listener, app).await.expect("signaling server");
}

#[cfg(test)]
mod tests;
