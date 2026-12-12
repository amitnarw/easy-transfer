//! LAN discovery (docs/04-network-paths.md ladder, rung 1):
//! UDP multicast announce + listen on 224.0.0.167:53317, unicast subnet
//! sweep probes, and mDNS (`_easytransfer._tcp.local.` via `mdns-sd`);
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
    /// Discovery probe (subnet sweep): the sender is asking peers to
    /// reply with their own announce unicast instead of announcing
    /// itself. Absent in legacy packets, hence the serde default.
    #[serde(default)]
    pub probe: bool,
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
        probe: false,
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
///
/// Deprecated: unauthenticated string fingerprints are spoofable and
/// are no longer trusted for anything security-relevant. Use
/// [`crate::crypto::Identity::fingerprint`] (hex SHA-256 of the
/// device's Ed25519 certificate) instead; shells are migrating away
/// from this helper.
#[deprecated(
    note = "spoofable unauthenticated fingerprint; use crypto::Identity::fingerprint() instead"
)]
pub fn fingerprint_for(alias: &str, port: u16) -> String {
    blake3::hash(format!("{alias}:{port}").as_bytes())
        .to_hex()
        .to_string()
}

/// QR pairing payload rendered by a serving desktop/CLI and scanned by a
/// phone to connect without LAN discovery. `v` is the payload schema
/// version (1 = original, 2 = adds the optional `pk` field);
/// `fp`/`did` carry the serving device fingerprint.
///
/// `pk` is the host's Ed25519 public key (base64url of the SPKI DER,
/// when present) so a joiner can pin the host identity out-of-band
/// before connecting. Absent in v1 payloads, hence the serde default
/// and skip-if-none serialization.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QrPayload {
    pub v: u32,
    pub name: String,
    pub ip: String,
    pub port: u16,
    pub fp: String,
    pub did: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pk: Option<String>,
}

/// Parse and validate a scanned QR payload. Versions 1 and 2 are
/// accepted (v2 adds the optional `pk` field; v1 payloads parse with
/// `pk == None`). Rejects oversized input, non-JSON garbage,
/// unsupported versions, non-IPv4 addresses, and port 0.
pub fn parse_qr_payload(raw: &str) -> anyhow::Result<QrPayload> {
    let trimmed = raw.trim();
    if trimmed.len() > 2048 {
        anyhow::bail!("qr payload too large: {} bytes (max 2048)", trimmed.len());
    }
    let payload: QrPayload = serde_json::from_str(trimmed).context("parsing qr payload JSON")?;
    if payload.v != 1 && payload.v != 2 {
        anyhow::bail!(
            "unsupported qr payload version {} (expected 1 or 2)",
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
    let group: std::net::Ipv4Addr = MULTICAST_ADDR.parse().context("parsing multicast group")?;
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
        probe: false,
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
        let recv =
            tokio::time::timeout(Duration::from_millis(500), socket.recv_from(&mut buf)).await;
        let Ok(Ok((len, src))) = recv else {
            continue;
        };
        let Ok(peer) = serde_json::from_slice::<Announce>(&buf[..len]) else {
            continue;
        };
        if peer.probe {
            if peer.fingerprint != fingerprint {
                eprintln!("[easy-transfer] responding to discovery probe from {src}");
                let _ = socket.send_to(&own_bytes, src).await;
            }
            continue;
        }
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

/// Sweep the local /24 with unicast discovery probes and collect the
/// announce replies for ~800 ms.
///
/// Sends a `probe: true` packet (fingerprint `"sweep"`, `announce: false`)
/// to every host `.1`–`.254` of the subnet of [`local_ipv4`] at
/// [`DEFAULT_PORT`] from a dedicated ephemeral socket. Peers running
/// [`discovery_loop`] answer probes with their own announce unicast to
/// the source address. Replies are parsed as [`Announce`] with
/// `announce == true` (the sweeper's own probes are skipped by
/// fingerprint), deduplicated by (ip, fingerprint), reported via
/// `on_peer`, and counted. Returns the number of newly-found peers, or
/// an error if `cancel` is set (checked between 100 ms collect slices).
pub async fn sweep_subnet(
    cancel: &CancelToken,
    on_peer: &Option<PeerCallback>,
    own_fingerprint: &str,
) -> anyhow::Result<usize> {
    let local: std::net::Ipv4Addr = local_ipv4()
        .parse()
        .context("parsing local IPv4 for subnet sweep")?;
    let octets = local.octets();

    let probe = Announce {
        alias: "sweeper".to_string(),
        version: "1.0".to_string(),
        device_type: "sweeper".to_string(),
        fingerprint: "sweep".to_string(),
        port: DEFAULT_PORT,
        protocol: "https".to_string(),
        announce: false,
        probe: true,
    };
    let probe_bytes = serde_json::to_vec(&probe)?;

    let socket = UdpSocket::bind("0.0.0.0:0").await?;
    for host in 1..=254u8 {
        check_cancelled(cancel)?;
        let dest = (
            std::net::Ipv4Addr::from([octets[0], octets[1], octets[2], host]),
            DEFAULT_PORT,
        );
        // Best-effort unicast; unreachable hosts simply never reply.
        let _ = socket.send_to(&probe_bytes, dest).await;
    }

    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut count: usize = 0;
    let mut buf = [0u8; 8192];
    let deadline = tokio::time::Instant::now() + Duration::from_millis(800);
    loop {
        check_cancelled(cancel)?;
        let now = tokio::time::Instant::now();
        if now >= deadline {
            break;
        }
        let slice = Duration::from_millis(100).min(deadline.duration_since(now));
        let recv = tokio::time::timeout(slice, socket.recv_from(&mut buf)).await;
        let Ok(Ok((len, src))) = recv else {
            continue;
        };
        let Ok(peer) = serde_json::from_slice::<Announce>(&buf[..len]) else {
            continue;
        };
        if !peer.announce
            || peer.fingerprint == "sweep"
            || (!own_fingerprint.is_empty() && peer.fingerprint == own_fingerprint)
        {
            continue;
        }
        let ip = src.ip().to_string();
        let key = (ip.clone(), peer.fingerprint.clone());
        if seen.insert(key) {
            count += 1;
            eprintln!(
                "[easy-transfer] discovered {} ({}) at {}:{} via sweep",
                peer.alias, peer.device_type, ip, peer.port
            );
            if let Some(cb) = on_peer {
                cb(PeerInfo { announce: peer, ip });
            }
        }
    }
    Ok(count)
}

/// mDNS service type, with the `.local.` domain suffix `mdns-sd` 0.22
/// requires for both registration and browsing.
const MDNS_SERVICE_TYPE: &str = "_easytransfer._tcp.local.";

/// Owns an mDNS [`mdns_sd::ServiceDaemon`] used for registration.
/// Call [`MdnsRegistration::shutdown`] (or drop) to stop advertising.
pub struct MdnsRegistration {
    daemon: mdns_sd::ServiceDaemon,
}

impl MdnsRegistration {
    /// Gracefully shut down the mDNS daemon (best-effort).
    pub fn shutdown(self) {
        let _ = self.daemon.shutdown();
    }
}

/// Register this device under `_easytransfer._tcp.local.` via mDNS,
/// publishing `fp`/`alias`/`device_type` TXT properties alongside the
/// SRV port. The instance name is `alias` as-is; the host name is
/// `"{alias}.local."`. `mdns-sd` 0.22's `ServiceInfo::new` takes
/// `(ty_domain, instance_name, host_name, ip, port, properties)`; an
/// empty address list with `enable_addr_auto()` lets the daemon fill
/// in this host's addresses (the crate's register-example pattern).
/// Keep the returned [`MdnsRegistration`] alive while advertising.
pub fn mdns_register(
    alias: &str,
    fingerprint: &str,
    device_type: &str,
    port: u16,
) -> anyhow::Result<MdnsRegistration> {
    let daemon = mdns_sd::ServiceDaemon::new().context("creating mDNS daemon")?;
    let host_name = format!("{alias}.local.");
    let properties = [
        ("fp", fingerprint),
        ("alias", alias),
        ("device_type", device_type),
    ];
    let service_info = mdns_sd::ServiceInfo::new(
        MDNS_SERVICE_TYPE,
        alias,
        &host_name,
        "",
        port,
        &properties[..],
    )
    .context("building mDNS service info")?
    .enable_addr_auto();
    daemon
        .register(service_info)
        .context("registering mDNS service")?;
    Ok(MdnsRegistration { daemon })
}

/// Browse `_easytransfer._tcp.local.` via mDNS until `cancel` is set.
///
/// BLOCKING: `mdns-sd`'s receiver is a flume channel; this polls
/// `recv_timeout(500ms)` and checks the cancel token each round, so
/// callers should run it on a dedicated thread. On
/// `ServiceResolved` the first IPv4 address (falling back to any
/// address) plus the TXT `fp`/`alias`/`device_type` properties are
/// turned into a synthetic [`Announce`] (`announce: true`), deduplicated
/// by (ip, fingerprint), logged, and reported via `on_peer`. The daemon
/// is shut down best-effort on every exit path.
pub fn mdns_browse_blocking(
    cancel: &CancelToken,
    on_peer: &Option<PeerCallback>,
) -> anyhow::Result<()> {
    let daemon = mdns_sd::ServiceDaemon::new().context("creating mDNS daemon")?;
    let receiver = match daemon.browse(MDNS_SERVICE_TYPE) {
        Ok(receiver) => receiver,
        Err(e) => {
            let _ = daemon.shutdown();
            return Err(e).context("browsing mDNS service type");
        }
    };

    let result = (|| -> anyhow::Result<()> {
        let mut seen: HashSet<(String, String)> = HashSet::new();
        loop {
            check_cancelled(cancel)?;
            let event = match receiver.recv_timeout(Duration::from_millis(500)) {
                Ok(event) => event,
                Err(mdns_sd::RecvTimeoutError::Timeout) => continue,
                Err(mdns_sd::RecvTimeoutError::Disconnected) => break,
            };
            let info = match event {
                mdns_sd::ServiceEvent::ServiceResolved(info) => info,
                _ => continue,
            };
            let addresses = info.get_addresses();
            // Prefer a non-loopback IPv4: mdns-sd auto-addresses can include
            // 127.0.0.1, which is useless as a peer address for others.
            // IPv4 only: peer addresses are dialed as "ip:port" and our
            // sockets are IPv4; an IPv6-only resolution is skipped (a
            // separate A resolution usually carries the IPv4).
            let ip = addresses
                .iter()
                .find(|addr| {
                    let ip = addr.to_ip_addr();
                    ip.is_ipv4() && !ip.is_loopback()
                })
                .or_else(|| addresses.iter().find(|addr| addr.is_ipv4()))
                .map(|addr| addr.to_ip_addr().to_string());
            let Some(ip) = ip else {
                continue;
            };
            let port = info.get_port();
            let alias = info
                .get_property_val_str("alias")
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    let hostname = info.get_hostname();
                    hostname
                        .strip_suffix(".local.")
                        .or_else(|| hostname.strip_suffix(".local"))
                        .unwrap_or(hostname)
                        .to_string()
                });
            let fingerprint = info.get_property_val_str("fp").unwrap_or("").to_string();
            let device_type = info
                .get_property_val_str("device_type")
                .unwrap_or("")
                .to_string();
            let announce = Announce {
                alias,
                version: "1.0".to_string(),
                device_type,
                fingerprint,
                port,
                protocol: "https".to_string(),
                announce: true,
                probe: false,
            };
            let key = (ip.clone(), announce.fingerprint.clone());
            if seen.insert(key) {
                eprintln!(
                    "[easy-transfer] discovered {} ({}) at {}:{} via mDNS",
                    announce.alias, announce.device_type, ip, announce.port
                );
                if let Some(cb) = on_peer {
                    cb(PeerInfo { announce, ip });
                }
            }
        }
        Ok(())
    })();

    let _ = daemon.shutdown();
    result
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
        assert_eq!(p.pk, None);
        // Surrounding whitespace (e.g. scanner padding) is tolerated.
        let padded = format!("  {raw}\n");
        assert_eq!(
            parse_qr_payload(&padded).expect("padded").ip,
            "192.168.1.42"
        );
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
    fn probe_packet_roundtrips() {
        let probe = Announce {
            alias: "sweeper".to_string(),
            version: "1.0".to_string(),
            device_type: "sweeper".to_string(),
            fingerprint: "sweep".to_string(),
            port: DEFAULT_PORT,
            protocol: "https".to_string(),
            announce: false,
            probe: true,
        };
        let bytes = serde_json::to_vec(&probe).expect("probe serializes");
        let parsed: Announce = serde_json::from_slice(&bytes).expect("probe packet parses");
        assert!(parsed.probe);
        assert!(!parsed.announce);
        assert_eq!(parsed.fingerprint, "sweep");
        assert_eq!(parsed.alias, "sweeper");
        assert_eq!(parsed.port, DEFAULT_PORT);
    }

    #[test]
    fn legacy_packet_without_probe_field_parses_with_probe_false() {
        // Wire format emitted before the probe field existed.
        let raw = r#"{"alias":"DESKTOP-1","version":"1.0","device_type":"desktop","fingerprint":"abc123","port":53317,"protocol":"https","announce":true}"#;
        let parsed: Announce = serde_json::from_str(raw).expect("legacy packet parses");
        assert!(!parsed.probe);
        assert!(parsed.announce);
        assert_eq!(parsed.fingerprint, "abc123");
    }

    #[test]
    fn v2_payload_with_pk_parses() {
        let raw = r#"{"v":2,"name":"x","ip":"192.168.1.42","port":53317,"fp":"f","did":"d","pk":"MCowBQYDK2VwAyEAabc"}"#;
        let p = parse_qr_payload(raw).expect("v2 payload with pk parses");
        assert_eq!(p.v, 2);
        assert_eq!(p.pk.as_deref(), Some("MCowBQYDK2VwAyEAabc"));
        // v2 without the optional pk still parses, with pk = None.
        let raw = r#"{"v":2,"name":"x","ip":"192.168.1.42","port":53317,"fp":"f","did":"d"}"#;
        let p = parse_qr_payload(raw).expect("v2 payload without pk parses");
        assert_eq!(p.pk, None);
    }

    #[test]
    fn wrong_version_rejected() {
        let raw = r#"{"v":3,"name":"x","ip":"192.168.1.42","port":53317,"fp":"f","did":"f"}"#;
        assert!(parse_qr_payload(raw).is_err());
    }
}
