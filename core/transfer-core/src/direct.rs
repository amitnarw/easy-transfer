//! Direct (P2P) transport helpers for P3 Phase 3 spike (docs/15):
//! iroh endpoint binding (identity = our existing Ed25519 seed), a
//! duplex adapter presenting one iroh bi-stream pair as a single
//! `AsyncRead + AsyncWrite` stream for the engine's `BoxedStream`
//! boundary, and path-event logging. The transfer flows themselves
//! (`serve_direct_once` / `send_files_direct`) live in `transfer.rs`
//! next to the WAN tunnel flows they mirror and fall back to.

use crate::crypto::Identity;
use crate::signaling::wan_debug;
use anyhow::Context;
use futures_util::StreamExt;
use iroh::endpoint::{default_relay_mode, presets};
use iroh::{Endpoint, EndpointId};
use std::io;
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context as TaskContext, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// Live direct endpoints (strong clones, deregistered on close), for
/// network-change notification. Android native code cannot observe
/// default-network switches, so shells must call
/// [`notify_network_change`] from their connectivity callbacks;
/// without it an endpoint bound on Wi-Fi keeps probing the dead
/// interface after a Wi-Fi→mobile switch and stalls (observed in
/// mobile trials, docs/15).
static DIRECT_ENDPOINTS: Mutex<Vec<Endpoint>> = Mutex::new(Vec::new());

/// Tell every live direct endpoint that the network may have changed
/// (re-probe paths, reconnect relay). Safe to call redundantly.
/// Returns how many endpoints were notified (diagnostics: 0 means no
/// transfer had a bound endpoint at the time of the switch).
pub async fn notify_network_change() -> usize {
    let endpoints: Vec<Endpoint> = DIRECT_ENDPOINTS
        .lock()
        .expect("endpoint registry poisoned")
        .clone();
    let count = endpoints.len();
    for endpoint in endpoints {
        endpoint.network_change().await;
    }
    count
}

/// Remove an endpoint from the live registry (call when closing it).
pub(crate) fn deregister_direct_endpoint(endpoint: &Endpoint) {
    let id = endpoint.id();
    DIRECT_ENDPOINTS
        .lock()
        .expect("endpoint registry poisoned")
        .retain(|e| e.id() != id);
}

pub(crate) const DIRECT_ALPN: &[u8] = b"et-p2p/1";

/// Bind an iroh endpoint for this device identity and wait until it
/// is online (registered with its home relay). Bind-on-demand: callers
/// create one per transfer and `close()` it afterwards (docs/15
/// lifecycle rule — never run 24/7 on mobile data).
///
/// Deliberately **no address discovery** (`presets::Minimal`, not
/// `presets::N0`): the N0 preset adds pkarr publish/resolve plus DNS
/// TXT lookup through `dns.iroh.link`. The M2 protocol exchanges live
/// addresses over the authenticated signaling tunnel, so discovery is
/// unnecessary; dropping it removes a dependency on n0's free DNS
/// service (which does not resolve on some networks, e.g. JioFiber,
/// docs/15 M2h) and avoids a doomed background lookup per connect.
/// Public N0 relays are kept for NAT traversal.
pub(crate) async fn bind_direct_endpoint(identity: &Identity) -> anyhow::Result<Endpoint> {
    let secret = identity
        .iroh_secret_key()
        .context("deriving iroh secret key from identity")?;
    // Bound the bind itself, not only `online()` below. Endpoint
    // creation can stall before any socket is usable when outbound
    // UDP is blocked (the Gate-5 firewall leg) or discovery hangs;
    // that `Err` is exactly what both callers turn into the tunnel
    // fallback (receiver offers `TUNNEL`, sender writes a tunnel
    // decision), whereas an unbounded hang stalls the whole transfer
    // with the receiver never sending its offer. A local bind is
    // fast, so 10s is ample; timeout here also bounds a peer's total
    // offer latency to bind (<=10s) + online (<=10s) = 20s, inside the
    // sender's 30s offer-status wait (`DIRECT_OFFER_TIMEOUT_SECS`).
    let endpoint = match tokio::time::timeout(
        std::time::Duration::from_secs(DIRECT_BIND_TIMEOUT_SECS),
        Endpoint::builder(presets::Minimal)
            .secret_key(secret)
            .alpns(vec![DIRECT_ALPN.to_vec()])
            .relay_mode(default_relay_mode())
            .bind(),
    )
    .await
    {
        Ok(res) => res.context("binding iroh endpoint")?,
        Err(_) => anyhow::bail!(
            "binding iroh endpoint timed out after {DIRECT_BIND_TIMEOUT_SECS}s \
             (UDP/firewall may be blocking the direct transport)"
        ),
    };
    DIRECT_ENDPOINTS
        .lock()
        .expect("endpoint registry poisoned")
        .push(endpoint.clone());
    // `online()` waits for a home relay. On mobile networks it can
    // hang (relay blocked/unreachable); the endpoint is still usable
    // over IP candidates exchanged via signaling, so bound the wait
    // and proceed (docs/15 M2g).
    if tokio::time::timeout(std::time::Duration::from_secs(DIRECT_ONLINE_TIMEOUT_SECS), endpoint.online())
        .await
        .is_err()
    {
        eprintln!(
            "[direct] endpoint online() timed out after {DIRECT_ONLINE_TIMEOUT_SECS}s (relay may be unreachable)"
        );
    }
    Ok(endpoint)
}

/// How long [`bind_direct_endpoint`] waits for a home relay before
/// returning the endpoint anyway (direct IP paths may still work).
pub(crate) const DIRECT_ONLINE_TIMEOUT_SECS: u64 = 10;

/// How long [`bind_direct_endpoint`] waits for the endpoint bind
/// itself before failing (callers fall back to the tunnel on `Err`).
/// With the online wait above, a direct-aware receiver therefore
/// always answers — offer or tunnel-only — within ~20s.
pub(crate) const DIRECT_BIND_TIMEOUT_SECS: u64 = 10;

/// `device_id` (b64url sha256 of the Ed25519 pubkey) for an iroh
/// endpoint id. The endpoint key is derived from the device identity,
/// so this must equal the peer device_id learned via PAKE/signaling.
pub(crate) fn endpoint_device_id(endpoint_id: EndpointId) -> String {
    crate::signaling::device_id_for_pubkey(endpoint_id.as_bytes())
}

/// One-line address summary for logs: the IP candidates and relay.
/// The relay presence is the key diagnostic for mobile NATs; the IP
/// list distinguishes loopback/LAN/global candidates during trials.
pub(crate) fn addr_summary(addr: &iroh::EndpointAddr) -> String {
    let relay = addr
        .relay_urls()
        .next()
        .map(|u| u.to_string())
        .unwrap_or_else(|| "none".to_string());
    let ips: Vec<String> = addr.ip_addrs().map(|a| a.to_string()).collect();
    format!(
        "relay={relay} ip_addrs={} [{}] id={}",
        ips.len(),
        ips.join(", "),
        addr.id
    )
}

/// Log the current path snapshot and selected-path changes (always);
/// open/close events only under `ET_DEBUG_WAN=1`. The snapshot is
/// taken immediately because selection usually happens during the
/// handshake, before the event stream is subscribed (observed on LAN,
/// docs/15 M2h); `Selected` events cover later path switches (relay
/// failover, network change).
pub(crate) fn spawn_path_log(conn: iroh::endpoint::Connection) {
    eprintln!("[direct] paths: {:?}", conn.paths());
    tokio::spawn(async move {
        let mut events = conn.path_events();
        while let Some(event) = events.next().await {
            match &event {
                iroh::endpoint::PathEvent::Selected { remote_addr, .. } => {
                    eprintln!("[direct] selected path: {remote_addr:?}");
                }
                other => {
                    if wan_debug() {
                        eprintln!("[direct] path event: {other:?}");
                    }
                }
            }
        }
    });
}

/// One iroh bi-stream pair presented as a single duplex byte stream
/// (read half ← peer, write half → peer), satisfying the engine's
/// `IoStream` blanket impl so it can be wrapped in TLS and handed to
/// `serve_stream` / `send_over_stream` unchanged.
pub(crate) struct DirectStream {
    send: iroh::endpoint::SendStream,
    recv: iroh::endpoint::RecvStream,
}

impl DirectStream {
    pub(crate) fn new(
        send: iroh::endpoint::SendStream,
        recv: iroh::endpoint::RecvStream,
    ) -> Self {
        Self { send, recv }
    }
}

impl AsyncRead for DirectStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.recv).poll_read(cx, buf)
    }
}

impl AsyncWrite for DirectStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        // Fully qualified: SendStream also has an inherent poll_write
        // returning iroh's WriteError, which would shadow the trait.
        tokio::io::AsyncWrite::poll_write(Pin::new(&mut self.send), cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.send).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.send).poll_shutdown(cx)
    }
}
