use super::*;
use ed25519_dalek::{Signer, SigningKey};
use futures_util::{SinkExt, StreamExt};
use std::net::SocketAddr;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message as ClientMessage;

type ClientStream =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

struct TestIdentity {
    signing_key: SigningKey,
    pubkey_b64: String,
    device_id: String,
}

fn identity(seed_byte: u8) -> TestIdentity {
    let signing_key = SigningKey::from_bytes(&[seed_byte; 32]);
    let pubkey = signing_key.verifying_key().to_bytes();
    TestIdentity {
        device_id: derive_device_id(&pubkey),
        pubkey_b64: STANDARD.encode(pubkey),
        signing_key,
    }
}

fn signed_register_value(
    id: &TestIdentity,
    alias: &str,
    device_type: &str,
    nonce: &str,
    ts: i64,
) -> Value {
    let canonical = canonical_register_message(nonce, &id.device_id, alias, ts);
    let sig = id.signing_key.sign(canonical.as_bytes());
    json!({
        "v": 1,
        "type": "register",
        "device_id": id.device_id,
        "pubkey": id.pubkey_b64,
        "alias": alias,
        "device_type": device_type,
        "version": "1.0",
        "caps": ["wan-tunnel"],
        "ts": ts,
        "sig": STANDARD.encode(sig.to_bytes()),
    })
}

async fn start_server() -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = app_router(AppState::default());
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (addr, handle)
}

async fn recv_json(stream: &mut ClientStream) -> Value {
    let item = tokio::time::timeout(Duration::from_secs(5), stream.next())
        .await
        .expect("timeout waiting for message")
        .expect("stream ended")
        .expect("ws error");
    match item {
        ClientMessage::Text(t) => serde_json::from_str(&t).expect("server sent non-JSON"),
        other => panic!("unexpected message: {other:?}"),
    }
}

async fn send_json(stream: &mut ClientStream, value: &Value) {
    stream
        .send(ClientMessage::Text(value.to_string().into()))
        .await
        .unwrap();
}

/// Connect and read the challenge. Returns (stream, nonce).
async fn connect(addr: SocketAddr) -> (ClientStream, String) {
    let (mut stream, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/v1/ws"))
        .await
        .unwrap();
    let challenge = recv_json(&mut stream).await;
    assert_eq!(challenge["type"], "challenge");
    assert_eq!(challenge["v"], 1);
    let nonce = challenge["nonce"].as_str().unwrap().to_string();
    assert_eq!(STANDARD.decode(&nonce).unwrap().len(), 32);
    (stream, nonce)
}

/// Connect + register successfully. Returns (stream, identity).
async fn connect_registered(
    addr: SocketAddr,
    seed_byte: u8,
    alias: &str,
) -> (ClientStream, TestIdentity) {
    let id = identity(seed_byte);
    let (mut stream, nonce) = connect(addr).await;
    let reg = signed_register_value(&id, alias, "desktop", &nonce, now_unix());
    send_json(&mut stream, &reg).await;
    let resp = recv_json(&mut stream).await;
    assert_eq!(resp["type"], "registered", "{resp}");
    assert_eq!(resp["server_version"], "1.0");
    assert_eq!(resp["turn_ttl_s"], 3600);
    (stream, id)
}

// ---------------------------------------------------------------------------
// Unit tests: derivation / canonical string / register validation / bucket
// ---------------------------------------------------------------------------

#[test]
fn device_id_known_vector() {
    // SHA-256 of 32 zero bytes =
    // 66687aadf862bd776c8fc18b8e9f8e20089714856ee233b3902a591d0d5f2925
    // b64url-nopad of that digest:
    assert_eq!(
        derive_device_id(&[0u8; 32]),
        "Zmh6rfhivXdsj8GLjp-OIAiXFIVu4jOzkCpZHQ1fKSU"
    );
    let id = derive_device_id(&[7u8; 32]);
    assert_eq!(id.len(), 43);
    assert!(!id.contains(['+', '/', '=']));
}

#[test]
fn canonical_string_exact() {
    assert_eq!(
        canonical_register_message("abcDEF=", "did-123", "My Phone", 1700000000),
        "abcDEF=|did-123|My Phone|1700000000"
    );
}

#[test]
fn validate_register_accepts_and_rejects() {
    let id = identity(3);
    let nonce = STANDARD.encode([9u8; 32]);
    let now = 1_700_000_000;

    let good = signed_register_value(&id, "Alice", "desktop", &nonce, now);
    let info = validate_register(&good, &nonce, now).expect("valid register");
    assert_eq!(info.device_id, id.device_id);
    assert_eq!(info.alias, "Alice");
    assert_eq!(info.pubkey_b64, id.pubkey_b64);

    // Boundary: exactly +-300s accepted.
    for ts in [now - 300, now + 300] {
        let v = signed_register_value(&id, "Alice", "desktop", &nonce, ts);
        assert!(validate_register(&v, &nonce, now).is_ok(), "ts={ts}");
    }
    // Stale / future ts rejected.
    for ts in [now - 301, now + 301] {
        let v = signed_register_value(&id, "Alice", "desktop", &nonce, ts);
        assert!(validate_register(&v, &nonce, now).is_err(), "ts={ts}");
    }

    // Wrong signature.
    let mut v = signed_register_value(&id, "Alice", "desktop", &nonce, now);
    v["sig"] = json!(STANDARD.encode([0u8; 64]));
    assert!(validate_register(&v, &nonce, now).is_err());

    // Signature over a different alias (tampered alias field).
    let mut v = signed_register_value(&id, "Alice", "desktop", &nonce, now);
    v["alias"] = json!("Mallory");
    assert!(validate_register(&v, &nonce, now).is_err());

    // Mismatched device_id.
    let other = identity(4);
    let mut v = signed_register_value(&id, "Alice", "desktop", &nonce, now);
    v["device_id"] = json!(other.device_id);
    assert!(validate_register(&v, &nonce, now).is_err());

    // Short pubkey.
    let mut v = signed_register_value(&id, "Alice", "desktop", &nonce, now);
    v["pubkey"] = json!(STANDARD.encode([1u8; 16]));
    assert!(validate_register(&v, &nonce, now).is_err());

    // Wrong nonce (signature was made for another challenge).
    let v = signed_register_value(&id, "Alice", "desktop", &nonce, now);
    assert!(validate_register(&v, &STANDARD.encode([8u8; 32]), now).is_err());
}

#[test]
fn token_bucket_burst_and_refill() {
    let t0 = Instant::now();
    let mut bucket = TokenBucket {
        tokens: RATE_BURST,
        last: t0,
        capacity: RATE_BURST,
        refill_per_sec: RATE_PER_SEC,
    };
    for _ in 0..20 {
        assert!(bucket.try_acquire(t0));
    }
    assert!(!bucket.try_acquire(t0));
    // +100ms refills 2 tokens at 20/s.
    let t1 = t0 + Duration::from_millis(100);
    assert!(bucket.try_acquire(t1));
    assert!(bucket.try_acquire(t1));
    assert!(!bucket.try_acquire(t1));
    // +1s caps at burst, not beyond.
    let t2 = t1 + Duration::from_secs(60);
    for _ in 0..20 {
        assert!(bucket.try_acquire(t2));
    }
    assert!(!bucket.try_acquire(t2));
}

// ---------------------------------------------------------------------------
// WS integration tests
// ---------------------------------------------------------------------------

#[tokio::test]
async fn register_ping_lookup_and_offline_presence() {
    let (addr, server) = start_server().await;
    let (mut a, ida) = connect_registered(addr, 1, "Alice").await;
    let (mut b, idb) = connect_registered(addr, 2, "Bob").await;

    // Ping -> pong.
    send_json(&mut a, &json!({"v": 1, "type": "ping"})).await;
    assert_eq!(recv_json(&mut a).await["type"], "pong");

    // Lookup online peer.
    send_json(
        &mut b,
        &json!({"v": 1, "id": "u1", "type": "lookup", "device_id": ida.device_id}),
    )
    .await;
    let p = recv_json(&mut b).await;
    assert_eq!(p["type"], "presence");
    assert_eq!(p["id"], "u1");
    assert_eq!(p["device_id"], ida.device_id);
    assert_eq!(p["online"], true);
    assert_eq!(p["alias"], "Alice");
    assert_eq!(p["device_type"], "desktop");
    assert_eq!(p["pubkey"], ida.pubkey_b64);
    assert!(p["last_seen"].as_i64().unwrap() > 0);

    // Lookup never-seen device.
    send_json(
        &mut b,
        &json!({"v": 1, "id": "u2", "type": "lookup", "device_id": "never-seen"}),
    )
    .await;
    let p = recv_json(&mut b).await;
    assert_eq!(p["online"], false);
    assert_eq!(p["alias"], Value::Null);
    assert_eq!(p["device_type"], Value::Null);
    assert_eq!(p["pubkey"], Value::Null);
    assert_eq!(p["last_seen"], 0);

    // Bob disconnects -> retained offline presence with nulls.
    drop(b);
    let mut offline = None;
    for _ in 0..100 {
        send_json(
            &mut a,
            &json!({"v": 1, "id": "ux", "type": "lookup", "device_id": idb.device_id}),
        )
        .await;
        let p = recv_json(&mut a).await;
        if p["online"] == false {
            offline = Some(p);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let p = offline.expect("bob should go offline");
    assert_eq!(p["alias"], Value::Null);
    assert_eq!(p["device_type"], Value::Null);
    assert_eq!(p["pubkey"], Value::Null);
    assert!(p["last_seen"].as_i64().unwrap() > 0);

    server.abort();
}

#[tokio::test]
async fn ping_before_register_is_unauthorized_then_register_works() {
    let (addr, server) = start_server().await;
    let id = identity(5);
    let (mut stream, nonce) = connect(addr).await;

    send_json(&mut stream, &json!({"v": 1, "type": "ping"})).await;
    let err = recv_json(&mut stream).await;
    assert_eq!(err["type"], "error");
    assert_eq!(err["code"], "unauthorized");

    // Connection still usable: register now succeeds.
    let reg = signed_register_value(&id, "Eve", "desktop", &nonce, now_unix());
    send_json(&mut stream, &reg).await;
    assert_eq!(recv_json(&mut stream).await["type"], "registered");

    server.abort();
}

#[tokio::test]
async fn bad_signature_rejected_and_closed() {
    let (addr, server) = start_server().await;
    let id = identity(6);
    let (mut stream, nonce) = connect(addr).await;

    let mut reg = signed_register_value(&id, "Mallory", "desktop", &nonce, now_unix());
    reg["sig"] = json!(STANDARD.encode([0u8; 64]));
    send_json(&mut stream, &reg).await;
    let err = recv_json(&mut stream).await;
    assert_eq!(err["type"], "error");
    assert_eq!(err["code"], "bad_signature");

    // Server closes after bad_signature.
    let after = tokio::time::timeout(Duration::from_secs(5), stream.next()).await;
    match after {
        Ok(Some(Ok(ClientMessage::Close(_)))) | Ok(None) | Ok(Some(Err(_))) => {}
        other => panic!("expected close after bad_signature, got {other:?}"),
    }

    server.abort();
}

#[tokio::test]
async fn second_register_is_already_registered() {
    let (addr, server) = start_server().await;
    let id = identity(7);
    let (mut stream, nonce) = connect(addr).await;
    let reg = signed_register_value(&id, "Dup", "desktop", &nonce, now_unix());
    send_json(&mut stream, &reg).await;
    assert_eq!(recv_json(&mut stream).await["type"], "registered");

    send_json(&mut stream, &reg).await;
    let err = recv_json(&mut stream).await;
    assert_eq!(err["code"], "already_registered");

    // Still registered / connection alive.
    send_json(&mut stream, &json!({"v": 1, "type": "ping"})).await;
    assert_eq!(recv_json(&mut stream).await["type"], "pong");

    server.abort();
}

#[tokio::test]
async fn unknown_type_and_non_json_and_oversized_are_bad_request() {
    let (addr, server) = start_server().await;
    let (mut stream, _id) = connect_registered(addr, 8, "Misc").await;

    send_json(&mut stream, &json!({"v": 1, "type": "bogus"})).await;
    let err = recv_json(&mut stream).await;
    assert_eq!(err["code"], "bad_request");

    stream
        .send(ClientMessage::Text("this is not json".into()))
        .await
        .unwrap();
    let err = recv_json(&mut stream).await;
    assert_eq!(err["code"], "bad_request");

    stream
        .send(ClientMessage::Text("x".repeat(70_000).into()))
        .await
        .unwrap();
    let err = recv_json(&mut stream).await;
    assert_eq!(err["code"], "bad_request");

    // Server still alive on this connection.
    send_json(&mut stream, &json!({"v": 1, "type": "ping"})).await;
    assert_eq!(recv_json(&mut stream).await["type"], "pong");

    server.abort();
}

#[tokio::test]
async fn rooms_relay_flow_and_peer_left() {
    let (addr, server) = start_server().await;
    let (mut a, ida) = connect_registered(addr, 11, "A").await;
    let (mut b, idb) = connect_registered(addr, 12, "B").await;
    let (mut c, _idc) = connect_registered(addr, 13, "C").await;
    let room = "0123456789abcdef0123456789abcdef";

    // Create.
    send_json(
        &mut a,
        &json!({"v": 1, "type": "create-room", "room_id": room}),
    )
    .await;
    let r = recv_json(&mut a).await;
    assert_eq!(r["type"], "room-created");
    assert_eq!(r["room_id"], room);

    // Duplicate create -> room_exists.
    send_json(
        &mut b,
        &json!({"v": 1, "type": "create-room", "room_id": room}),
    )
    .await;
    let r = recv_json(&mut b).await;
    assert_eq!(r["code"], "room_exists");

    // Relay alone in room -> peer_not_found.
    send_json(
        &mut a,
        &json!({"v": 1, "type": "relay", "room_id": room, "data": "aGVsbG8="}),
    )
    .await;
    let r = recv_json(&mut a).await;
    assert_eq!(r["code"], "peer_not_found");

    // Join nonexistent -> room_not_found.
    send_json(
        &mut c,
        &json!({"v": 1, "type": "join-room", "room_id": "nope"}),
    )
    .await;
    let r = recv_json(&mut c).await;
    assert_eq!(r["code"], "room_not_found");

    // Join succeeds: both sides notified.
    send_json(
        &mut b,
        &json!({"v": 1, "type": "join-room", "room_id": room}),
    )
    .await;
    let rb = recv_json(&mut b).await;
    assert_eq!(rb["type"], "room-peer-joined");
    assert_eq!(rb["room_id"], room);
    let ra = recv_json(&mut a).await;
    assert_eq!(ra["type"], "room-peer-joined");

    // Third join -> room_full.
    send_json(
        &mut c,
        &json!({"v": 1, "type": "join-room", "room_id": room}),
    )
    .await;
    let r = recv_json(&mut c).await;
    assert_eq!(r["code"], "room_full");

    // Non-member relay -> not_in_room.
    send_json(
        &mut c,
        &json!({"v": 1, "type": "relay", "room_id": room, "data": "aGVsbG8="}),
    )
    .await;
    let r = recv_json(&mut c).await;
    assert_eq!(r["code"], "not_in_room");

    // Relay A -> B, opaque data forwarded verbatim with `from`.
    send_json(
        &mut a,
        &json!({"v": 1, "type": "relay", "room_id": room, "data": "b3BpcXVlLWNpcGhlcnRleHQ="}),
    )
    .await;
    let r = recv_json(&mut b).await;
    assert_eq!(r["type"], "relay");
    assert_eq!(r["room_id"], room);
    assert_eq!(r["from"], ida.device_id);
    assert_eq!(r["data"], "b3BpcXVlLWNpcGhlcnRleHQ=");

    // Relay B -> A.
    send_json(
        &mut b,
        &json!({"v": 1, "type": "relay", "room_id": room, "data": "cmVwbHk="}),
    )
    .await;
    let r = recv_json(&mut a).await;
    assert_eq!(r["type"], "relay");
    assert_eq!(r["from"], idb.device_id);
    assert_eq!(r["data"], "cmVwbHk=");

    // B disconnects: room destroyed, A notified.
    drop(b);
    let r = recv_json(&mut a).await;
    assert_eq!(r["type"], "room-peer-left");
    assert_eq!(r["room_id"], room);

    // Room is gone now.
    send_json(
        &mut c,
        &json!({"v": 1, "type": "join-room", "room_id": room}),
    )
    .await;
    let r = recv_json(&mut c).await;
    assert_eq!(r["code"], "room_not_found");

    server.abort();
}

#[tokio::test]
async fn rate_limit_closes_flooding_connection() {
    let (addr, server) = start_server().await;
    let (mut stream, _id) = connect_registered(addr, 21, "Flood").await;

    // Flood pings without reading; server should emit rate_limited and close.
    for _ in 0..200 {
        if stream
            .send(ClientMessage::Text(
                json!({"v": 1, "type": "ping"}).to_string().into(),
            ))
            .await
            .is_err()
        {
            break;
        }
    }
    let mut saw_rate_limited = false;
    for _ in 0..300 {
        match tokio::time::timeout(Duration::from_secs(5), stream.next()).await {
            Ok(Some(Ok(ClientMessage::Text(t)))) => {
                let v: Value = serde_json::from_str(&t).unwrap();
                if v["type"] == "error" && v["code"] == "rate_limited" {
                    saw_rate_limited = true;
                    break;
                }
            }
            Ok(Some(Ok(ClientMessage::Close(_)))) | Ok(None) | Ok(Some(Err(_))) => break,
            Err(_) => break,
            _ => continue,
        }
    }
    assert!(saw_rate_limited, "expected rate_limited error");

    server.abort();
}

#[tokio::test]
async fn swarm_room_unicast_broadcast_unknown_target_and_survivor() {
    let (addr, server) = start_server().await;
    let (mut a, ida) = connect_registered(addr, 31, "Src").await;
    let (mut b, idb) = connect_registered(addr, 32, "RecvA").await;
    let (mut c, _idc) = connect_registered(addr, 33, "RecvB").await;
    let (mut d, _idd) = connect_registered(addr, 34, "Late").await;
    let room = "swarm-room-1";

    // Create a swarm room.
    send_json(
        &mut a,
        &json!({"v": 1, "type": "create-room", "room_id": room, "swarm": true}),
    )
    .await;
    let r = recv_json(&mut a).await;
    assert_eq!(r["type"], "room-created");
    assert_eq!(r["room_id"], room);

    // B joins (third-member behaviour is exercised by C below):
    // both sides notified.
    send_json(
        &mut b,
        &json!({"v": 1, "type": "join-room", "room_id": room}),
    )
    .await;
    assert_eq!(recv_json(&mut b).await["type"], "room-peer-joined");
    assert_eq!(recv_json(&mut a).await["type"], "room-peer-joined");

    // C joins as third member; the creator and B are both notified.
    send_json(
        &mut c,
        &json!({"v": 1, "type": "join-room", "room_id": room}),
    )
    .await;
    let rc = recv_json(&mut c).await;
    assert_eq!(rc["type"], "room-peer-joined");
    assert_eq!(rc["peer_device_id"], ida.device_id);
    assert_eq!(recv_json(&mut a).await["type"], "room-peer-joined");
    let rb = recv_json(&mut b).await;
    assert_eq!(rb["type"], "room-peer-joined");
    assert_eq!(rb["peer_device_id"], _idc.device_id);

    // Unicast A -> C only.
    send_json(
        &mut a,
        &json!({"v": 1, "type": "relay", "room_id": room, "to": _idc.device_id, "data": "dW5pY2FzdC10by1j"}),
    )
    .await;
    let r = recv_json(&mut c).await;
    assert_eq!(r["type"], "relay");
    assert_eq!(r["from"], ida.device_id);
    assert_eq!(r["data"], "dW5pY2FzdC10by1j");

    // Broadcast (no `to`) A -> B and C. B's first relay must be this
    // broadcast, proving B never received the unicast above.
    send_json(
        &mut a,
        &json!({"v": 1, "type": "relay", "room_id": room, "data": "YnJvYWRjYXN0"}),
    )
    .await;
    let r = recv_json(&mut b).await;
    assert_eq!(r["type"], "relay");
    assert_eq!(r["from"], ida.device_id);
    assert_eq!(r["data"], "YnJvYWRjYXN0");
    let r = recv_json(&mut c).await;
    assert_eq!(r["data"], "YnJvYWRjYXN0");

    // Unknown target -> no_such_member; connection stays usable.
    send_json(
        &mut a,
        &json!({"v": 1, "type": "relay", "room_id": room, "to": "no-such-device-id", "data": "aGVsbG8="}),
    )
    .await;
    let r = recv_json(&mut a).await;
    assert_eq!(r["type"], "error");
    assert_eq!(r["code"], "no_such_member");

    // Self-target is likewise no_such_member (targets are other members).
    send_json(
        &mut a,
        &json!({"v": 1, "type": "relay", "room_id": room, "to": ida.device_id, "data": "aGVsbG8="}),
    )
    .await;
    let r = recv_json(&mut a).await;
    assert_eq!(r["code"], "no_such_member");

    send_json(&mut a, &json!({"v": 1, "type": "ping"})).await;
    assert_eq!(recv_json(&mut a).await["type"], "pong");

    // Unicast B -> C.
    send_json(
        &mut b,
        &json!({"v": 1, "type": "relay", "room_id": room, "to": _idc.device_id, "data": "Yi10by1j"}),
    )
    .await;
    let r = recv_json(&mut c).await;
    assert_eq!(r["from"], idb.device_id);
    assert_eq!(r["data"], "Yi10by1j");

    // B leaves: swarm room survives, remaining members notified.
    drop(b);
    assert_eq!(recv_json(&mut a).await["type"], "room-peer-left");
    assert_eq!(recv_json(&mut c).await["type"], "room-peer-left");

    // A <-> C relay still works after B left.
    send_json(
        &mut a,
        &json!({"v": 1, "type": "relay", "room_id": room, "to": _idc.device_id, "data": "c3RpbGwtdG9nZXRoZXI="}),
    )
    .await;
    let r = recv_json(&mut c).await;
    assert_eq!(r["data"], "c3RpbGwtdG9nZXRoZXI=");

    // A late member can still join the surviving swarm room.
    send_json(
        &mut d,
        &json!({"v": 1, "type": "join-room", "room_id": room}),
    )
    .await;
    assert_eq!(recv_json(&mut d).await["type"], "room-peer-joined");
    assert_eq!(recv_json(&mut a).await["type"], "room-peer-joined");
    assert_eq!(recv_json(&mut c).await["type"], "room-peer-joined");

    server.abort();
}

#[tokio::test]
async fn swarm_room_full_at_eight() {
    let (addr, server) = start_server().await;
    let mut streams: Vec<ClientStream> = Vec::new();
    for seed in 51u8..=59u8 {
        let (stream, _id) = connect_registered(addr, seed, "Member").await;
        streams.push(stream);
    }
    let room = "swarm-full-room";

    send_json(
        &mut streams[0],
        &json!({"v": 1, "type": "create-room", "room_id": room, "swarm": true}),
    )
    .await;
    assert_eq!(recv_json(&mut streams[0]).await["type"], "room-created");

    // Members 2..=8 join successfully (join notifications to earlier
    // members accumulate unread, which is fine on loopback).
    for idx in 1..=7usize {
        send_json(
            &mut streams[idx],
            &json!({"v": 1, "type": "join-room", "room_id": room}),
        )
        .await;
        let r = recv_json(&mut streams[idx]).await;
        assert_eq!(r["type"], "room-peer-joined", "member {idx}: {r}");
    }

    // Ninth member -> room_full with the swarm capacity in the text.
    send_json(
        &mut streams[8],
        &json!({"v": 1, "type": "join-room", "room_id": room}),
    )
    .await;
    let r = recv_json(&mut streams[8]).await;
    assert_eq!(r["type"], "error");
    assert_eq!(r["code"], "room_full");
    assert_eq!(r["message"], "room already has 8 members");

    server.abort();
}
