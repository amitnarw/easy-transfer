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
use iroh::endpoint::presets;
use iroh::{Endpoint, EndpointId};
use std::io;
use std::pin::Pin;
use std::task::{Context as TaskContext, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

pub(crate) const DIRECT_ALPN: &[u8] = b"et-p2p/1";

/// Bind an iroh endpoint for this device identity (`presets::N0`:
/// public relays + DNS discovery, no account/VPS) and wait until it
/// is online (registered with its home relay). Bind-on-demand: callers
/// create one per transfer and `close()` it afterwards (docs/15
/// lifecycle rule — never run 24/7 on mobile data).
pub(crate) async fn bind_direct_endpoint(identity: &Identity) -> anyhow::Result<Endpoint> {
    let secret = identity
        .iroh_secret_key()
        .context("deriving iroh secret key from identity")?;
    let endpoint = Endpoint::builder(presets::N0)
        .secret_key(secret)
        .alpns(vec![DIRECT_ALPN.to_vec()])
        .bind()
        .await
        .context("binding iroh endpoint")?;
    endpoint.online().await;
    Ok(endpoint)
}

/// The `EndpointId` a peer pubkey (raw Ed25519, as carried by signaling
/// register/lookup) dials to. iroh identifies endpoints by pubkey, so
/// this is the same keypair as the pinned TLS certificate identity.
pub(crate) fn peer_endpoint_id(pubkey: [u8; 32]) -> anyhow::Result<EndpointId> {
    iroh::PublicKey::from_bytes(&pubkey)
        .map(EndpointId::from)
        .context("peer pubkey is not a valid iroh public key")
}

/// Log selected-path changes (always) and open/close events (under
/// `ET_DEBUG_WAN=1`). The selected path line is the Phase 3 trial
/// measurement artifact: direct address vs relay URL.
pub(crate) fn spawn_path_log(conn: iroh::endpoint::Connection) {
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
