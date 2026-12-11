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
