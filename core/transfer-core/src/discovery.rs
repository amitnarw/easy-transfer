//! LAN discovery stubs for P0 (full ladder in docs/04-network-paths.md):
//! UDP multicast announce + subnet register sweep. mDNS (`_easytransfer._tcp`
//! via `mdns-sd`) lands with the P1 shells; QR/manual-IP always available.

use crate::protocol::{DEFAULT_PORT, MULTICAST_ADDR};
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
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
