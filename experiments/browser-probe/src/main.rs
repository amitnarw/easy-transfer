//! P4 browser-receiver spike, Rust side (PAKE role A).
//!
//! Uses the REAL engine `PakeState` (role A, OS-random scalar) and
//! exchanges messages with the from-scratch TS implementation in
//! `ts/probe.mjs` (role B, fixed scalar) through JSON files:
//!
//! 1. This probe writes `a.json` {"a_msg": hex} and waits.
//! 2. TS reads it, finishes as B, writes `ts-out.json` (b_msg, keys,
//!    tags, its own tunnel frame).
//! 3. This probe finishes as A, cross-checks keys/tags, decrypts the
//!    TS frame, encrypts its own frame, writes `rust-out.json`.
//! 4. TS decrypts `frame_from_a` and records PASS/FAIL.
//!
//! Tunnel frame format replicated from
//! `core/transfer-core/src/tunnel.rs`: `[0x03] || counter:u64be ||
//! ChaCha20Poly1305 ciphertext+tag`, nonce = `0u32be || counter`.
//!
//! Usage: browser-probe <a.json> <ts-out.json> <rust-out.json>

use std::path::Path;
use std::time::{Duration, Instant};

use chacha20poly1305::{
    aead::{Aead, KeyInit},
    ChaCha20Poly1305, Key, Nonce,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use transfer_core::crypto::pake::{verify_peer_tag, PakeKeys, PakeState};

const PASSWORD: [u8; 16] = [7u8; 16];
const ID_A: &[u8] = b"host-device-id";
const ID_B: &[u8] = b"joiner-device-id";

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("valid hex"))
        .collect()
}

fn pattern() -> Vec<u8> {
    (0..1000u32).map(|i| (i % 251) as u8).collect()
}

fn nonce_for_counter(counter: u64) -> Nonce {
    let mut nonce = [0u8; 12];
    nonce[4..12].copy_from_slice(&counter.to_be_bytes());
    Nonce::from(nonce)
}

fn encrypt_frame(key: &[u8; 32], counter: u64, plaintext: &[u8]) -> Vec<u8> {
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
    let ciphertext = cipher
        .encrypt(&nonce_for_counter(counter), plaintext)
        .expect("encrypt");
    let mut frame = Vec::with_capacity(1 + 8 + ciphertext.len());
    frame.push(0x03);
    frame.extend_from_slice(&counter.to_be_bytes());
    frame.extend_from_slice(&ciphertext);
    frame
}

fn decrypt_frame(key: &[u8; 32], frame: &[u8]) -> Option<Vec<u8>> {
    if frame.len() < 1 + 8 + 16 || frame[0] != 0x03 {
        return None;
    }
    let mut ctr = [0u8; 8];
    ctr.copy_from_slice(&frame[1..9]);
    let counter = u64::from_be_bytes(ctr);
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
    cipher
        .decrypt(&nonce_for_counter(counter), &frame[9..])
        .ok()
}

fn read_json(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_json(path: &Path, value: &Value) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, serde_json::to_string_pretty(value).unwrap()).expect("write json");
}

fn wait_for(path: &Path, timeout: Duration) -> Value {
    let start = Instant::now();
    loop {
        if let Some(v) = read_json(path) {
            return v;
        }
        if start.elapsed() > timeout {
            panic!("timed out waiting for {}", path.display());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 4 {
        eprintln!("usage: browser-probe <a.json> <ts-out.json> <rust-out.json>");
        std::process::exit(2);
    }
    let (a_path, ts_path, rust_path) = (
        Path::new(&args[1]),
        Path::new(&args[2]),
        Path::new(&args[3]),
    );

    let (a_state, a_msg) = PakeState::start_a(&PASSWORD, ID_A, ID_B);
    write_json(a_path, &json!({ "a_msg": to_hex(&a_msg) }));
    eprintln!("wrote {} (a_msg {} bytes); waiting for TS b_msg...", a_path.display(), a_msg.len());

    let ts = wait_for(ts_path, Duration::from_secs(300));
    let b_msg = from_hex(ts["b_msg"].as_str().expect("ts b_msg"));
    let ts_frame = from_hex(ts["frame_self"].as_str().expect("ts frame_self"));

    let a_keys: PakeKeys = a_state.finish(&b_msg).expect("A finish");
    let tag_ok = verify_peer_tag(&a_keys, &from_hex(ts["own_tag"].as_str().expect("ts own_tag")))
        .is_ok()
        && {
            let peer_expected = from_hex(ts["peer_tag"].as_str().expect("ts peer_tag"));
            peer_expected == a_keys.own_tag.to_vec()
        };
    let keys_cross_ok = a_keys.send_key.to_vec()
        == from_hex(ts["b_recv_key"].as_str().expect("ts b_recv"))
        && a_keys.recv_key.to_vec()
            == from_hex(ts["b_send_key"].as_str().expect("ts b_send"));

    let mut th_hasher = Sha256::new();
    th_hasher.update(&a_msg);
    th_hasher.update(&b_msg);
    let th: [u8; 32] = th_hasher.finalize().into();

    let plaintext = pattern();
    let frame_from_a = encrypt_frame(&a_keys.send_key, 0, &plaintext);
    let decrypt_ts_ok = decrypt_frame(&a_keys.recv_key, &ts_frame)
        .map(|pt| pt == plaintext)
        .unwrap_or(false);

    write_json(
        rust_path,
        &json!({
            "a_msg": to_hex(&a_msg),
            "b_msg": to_hex(&b_msg),
            "th": to_hex(&th),
            "a_send_key": to_hex(&a_keys.send_key),
            "a_recv_key": to_hex(&a_keys.recv_key),
            "own_tag": to_hex(&a_keys.own_tag),
            "peer_tag": to_hex(&a_keys.peer_tag),
            "frame_from_a": to_hex(&frame_from_a),
            "tag_cross_ok": tag_ok,
            "keys_cross_ok": keys_cross_ok,
            "decrypt_ts_frame_ok": decrypt_ts_ok,
        }),
    );
    eprintln!(
        "done: tag_cross_ok={tag_ok} keys_cross_ok={keys_cross_ok} decrypt_ts_frame_ok={decrypt_ts_ok}"
    );
    if !(tag_ok && keys_cross_ok && decrypt_ts_ok) {
        std::process::exit(1);
    }
}
