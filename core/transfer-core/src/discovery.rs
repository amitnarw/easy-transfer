//! LAN discovery (docs/04-network-paths.md ladder, rung 1):
//! UDP multicast announce + listen on 224.0.0.167:53317. Subnet register
//! sweep and mDNS (`_easytransfer._tcp` via `mdns-sd`) land later;
//! QR/manual-IP always available as fallback.

use crate::protocol::{DEFAULT_PORT, MULTICAST_ADDR};
use crate::transfer::{check_cancelled, CancelToken};
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Announce {
    pub alias: String,
    pub version: String,
    pub device_type: String, // mobile | desktop | web | headless | server
    pub fingerprint: String,
    pub port: u16,
    pub protocol: String, // "https"
    pub announce: bool,
}

/// Send one multicast announcement to 224.0.0.167:53317.
/// Callers on Android must hold a MulticastLock (Kotlin shell, P1).
pub async fn announce(alias: &str, fingerprint: &str) -> anyhow::Result<()> {
    let socket = UdpSocket::bind("0.0.0.0:0").await?;
    let msg = Announce {
        alias: alias.to_string(),
        version: "1.0".into(),
        device_type: "desktop".into(),
        fingerprint: fingerprint.to_string(),
        port: DEFAULT_PORT,
        protocol: "https".into(),
        announce: true,
    };
    let bytes = serde_json::to_vec(&msg)?;
    let dest: SocketAddr = format!("{MULTICAST_ADDR}:{DEFAULT_PORT}")
        .parse()
        .context("parsing multicast addr")?;
    // Best-effort: multicast TTL/group support varies by NIC/router.
    let _ = socket.send_to(&bytes, dest).await;
    Ok(())
}

/// A peer seen on the LAN (its own announce + source IP from the packet).
#[derive(Debug, Clone)]
pub struct PeerInfo {
    pub announce: Announce,
    pub ip: String,
}

/// Called once per newly-seen peer (ip+fingerprint), not per packet.
pub type PeerCallback = Arc<dyn Fn(PeerInfo) + Send + Sync + 'static>;

/// Stable-ish fingerprint for a device with no persisted identity yet
/// (CLI/desktop): BLAKE3 of "alias:port". Android shell passes a
/// persisted random device id instead.
pub fn fingerprint_for(alias: &str, port: u16) -> String {
    blake3::hash(format!("{alias}:{port}").as_bytes())
        .to_hex()
        .to_string()
}

/// QR pairing payload rendered by a serving desktop/CLI and scanned by a
/// phone to connect without LAN discovery. `v` is the payload schema
/// version (currently 1); `fp`/`did` carry the serving device fingerprint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QrPayload {
    pub v: u32,
    pub name: String,
    pub ip: String,
    pub port: u16,
    pub fp: String,
    pub did: String,
}

/// Parse and validate a scanned QR payload. Rejects oversized input,
/// non-JSON garbage, unsupported versions, non-IPv4 addresses, and port 0.
pub fn parse_qr_payload(raw: &str) -> anyhow::Result<QrPayload> {
    let trimmed = raw.trim();
    if trimmed.len() > 2048 {
        anyhow::bail!(
            "qr payload too large: {} bytes (max 2048)",
            trimmed.len()
        );
    }
    let payload: QrPayload =
        serde_json::from_str(trimmed).context("parsing qr payload JSON")?;
    if payload.v != 1 {
        anyhow::bail!(
            "unsupported qr payload version {} (expected 1)",
            payload.v
        );
    }
    payload
        .ip
        .parse::<std::net::Ipv4Addr>()
        .with_context(|| format!("invalid IPv4 address in qr payload: {:?}", payload.ip))?;
    if payload.port == 0 {
        anyhow::bail!("qr payload port must be non-zero");
    }
    Ok(payload)
}

/// Best-effort LAN IPv4 of this host: bind a UDP socket and "connect" it
/// toward the multicast group (no traffic sent) so the OS picks the
/// outgoing interface address. Falls back to 127.0.0.1 on any error.
pub fn local_ipv4() -> String {
    fn probe() -> Option<String> {
        let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
        socket.connect((MULTICAST_ADDR, DEFAULT_PORT)).ok()?;
        match socket.local_addr().ok()?.ip() {
            std::net::IpAddr::V4(ip) => Some(ip.to_string()),
            std::net::IpAddr::V6(_) => None,
        }
    }
    probe().unwrap_or_else(|| "127.0.0.1".to_string())
}

/// Announce ourselves and listen for peers until `cancel` is set.
///
/// Binds UDP 0.0.0.0:53317 (same number as the TCP listener — different
/// protocol, no conflict), joins the multicast group, re-announces every
/// 2 s, and reports each newly-seen peer via `on_peer`. Our own announces
/// (matching `fingerprint`) are ignored. Returns Err on bind/cancel.
pub async fn discovery_loop(
    alias: String,
    fingerprint: String,
    device_type: String,
    cancel: &CancelToken,
    on_peer: &Option<PeerCallback>,
) -> anyhow::Result<()> {
    let socket = UdpSocket::bind(("0.0.0.0", DEFAULT_PORT)).await?;
    let group: std::net::Ipv4Addr = MULTICAST_ADDR
        .parse()
        .context("parsing multicast group")?;
    // Best-effort join: some NICs/drivers refuse; sending still works.
    let _ = socket.join_multicast_v4(group, std::net::Ipv4Addr::UNSPECIFIED);

    let dest: SocketAddr = format!("{MULTICAST_ADDR}:{DEFAULT_PORT}")
        .parse()
        .context("parsing multicast addr")?;
    let own = Announce {
        alias: alias.clone(),
        version: "1.0".to_string(),
        device_type: device_type.clone(),
        fingerprint: fingerprint.clone(),
        port: DEFAULT_PORT,
        protocol: "https".to_string(),
        announce: true,
    };
    let own_bytes = serde_json::to_vec(&own)?;

    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut buf = [0u8; 8192];
    let mut announce_at = tokio::time::Instant::now() - Duration::from_secs(2);
    loop {
        check_cancelled(cancel)?;
        if announce_at.elapsed() >= Duration::from_secs(2) {
            let _ = socket.send_to(&own_bytes, dest).await;
            announce_at = tokio::time::Instant::now();
        }
        let recv = tokio::time::timeout(Duration::from_millis(500), socket.recv_from(&mut buf)).await;
        let Ok(Ok((len, src))) = recv else {
            continue;
        };
        let Ok(peer) = serde_json::from_slice::<Announce>(&buf[..len]) else {
            continue;
        };
        if peer.fingerprint == fingerprint || !peer.announce {
            continue;
        }
        let key = (src.ip().to_string(), peer.fingerprint.clone());
        if !seen.contains(&key) {
            seen.insert(key.clone());
            eprintln!(
                "[easy-transfer] discovered {} ({}) at {}:{}",
                peer.alias, peer.device_type, key.0, peer.port
            );
            if let Some(cb) = on_peer {
                cb(PeerInfo {
                    announce: peer,
                    ip: key.0.clone(),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_valid_payload_parses() {
        let raw = r#"{"v":1,"name":"DESKTOP-1","ip":"192.168.1.42","port":53317,"fp":"abc123","did":"abc123"}"#;
        let p = parse_qr_payload(raw).expect("valid payload");
        assert_eq!(p.v, 1);
        assert_eq!(p.name, "DESKTOP-1");
        assert_eq!(p.ip, "192.168.1.42");
        assert_eq!(p.port, 53317);
        assert_eq!(p.fp, "abc123");
        assert_eq!(p.did, "abc123");
        // Surrounding whitespace (e.g. scanner padding) is tolerated.
        let padded = format!("  {raw}\n");
        assert_eq!(parse_qr_payload(&padded).expect("padded").ip, "192.168.1.42");
    }

    #[test]
    fn garbage_rejected() {
        assert!(parse_qr_payload("not json at all").is_err());
        assert!(parse_qr_payload("").is_err());
        assert!(parse_qr_payload(r#"{"v":1}"#).is_err());
    }

    #[test]
    fn bad_ip_rejected() {
        let raw = r#"{"v":1,"name":"x","ip":"999.1.2.3","port":53317,"fp":"f","did":"f"}"#;
        assert!(parse_qr_payload(raw).is_err());
        let v6 = r#"{"v":1,"name":"x","ip":"::1","port":53317,"fp":"f","did":"f"}"#;
        assert!(parse_qr_payload(v6).is_err());
    }

    #[test]
    fn wrong_version_rejected() {
        let raw = r#"{"v":2,"name":"x","ip":"192.168.1.42","port":53317,"fp":"f","did":"f"}"#;
        assert!(parse_qr_payload(raw).is_err());
    }
}
