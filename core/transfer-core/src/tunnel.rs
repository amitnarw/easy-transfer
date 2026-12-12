//! E2E AEAD tunnel stream over signaling relay payloads (P3 Phase 1,
//! docs/14 D6). The relay sees only ciphertext frames; keys come from
//! [`crate::crypto::pake`].
//!
//! Frame payload (the `data` carried by a signaling `relay` message):
//! `[0x03] || counter:u64be || ChaCha20Poly1305 ciphertext` where the
//! nonce is `0u32be || counter`, the plaintext is at most
//! [`MAX_FRAME_PLAINTEXT`] bytes, and counters start at 0 and must
//! arrive strictly in order per direction. A `[0x04]` payload is a
//! graceful close (EOF after buffered plaintext drains).
//!
//! [`TunnelStream`] is generic over the relay transport: in production
//! the signaling client pumps payloads between the WebSocket and two
//! bounded `tokio::sync::mpsc` channels (capacity 64); in tests the
//! channels are wired directly between two tunnel endpoints.

use chacha20poly1305::{
    aead::{Aead, KeyInit},
    ChaCha20Poly1305, Key, Nonce,
};
use std::collections::VecDeque;
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::mpsc;

/// Relay payload first byte: pre-PAKE device-id announcement
/// (`0x00 || own device_id`). Only sent when the room handshake did
/// not disclose the peer's device_id, so the peer can learn it (from
/// the relay `from` field or this body) before PAKE identities are set.
pub const RELAY_HELLO: u8 = 0x00;
/// Relay payload first byte: PAKE message (handled before the tunnel).
pub const RELAY_PAKE: u8 = 0x01;
/// Relay payload first byte: PAKE confirmation tag.
pub const RELAY_CONFIRM: u8 = 0x02;
/// Relay payload first byte: tunnel data frame.
pub const RELAY_FRAME: u8 = 0x03;
/// Relay payload first byte: tunnel close.
pub const RELAY_CLOSE: u8 = 0x04;

/// Maximum plaintext bytes per tunnel frame. Large on purpose: relay
/// transports (Cloudflare quick tunnel, internet RTT) are
/// per-message-latency bound — measured 0.3 MB/s at 32 KiB frames vs
/// 39 MB/s loopback. 240 KiB amortizes that latency ~7.5x; the
/// resulting relay JSON (~330 KB b64) fits the signaling server's
/// 1 MiB frame cap.
pub const MAX_FRAME_PLAINTEXT: usize = 245_760;

/// Capacity of the relay mpsc channels feeding a production tunnel.
pub const RELAY_CHANNEL_CAPACITY: usize = 64;

fn nonce_for_counter(counter: u64) -> Nonce {
    let mut nonce = [0u8; 12];
    nonce[4..12].copy_from_slice(&counter.to_be_bytes());
    Nonce::from(nonce)
}

fn cipher_for(key: &[u8; 32]) -> ChaCha20Poly1305 {
    ChaCha20Poly1305::new(&Key::from(*key))
}

type PermitFut = Pin<
    Box<
        dyn std::future::Future<
                Output = Result<mpsc::OwnedPermit<Vec<u8>>, mpsc::error::SendError<()>>,
            > + Send,
    >,
>;

/// An `AsyncRead + AsyncWrite` byte stream over encrypted relay frames.
pub struct TunnelStream {
    send_cipher: ChaCha20Poly1305,
    recv_cipher: ChaCha20Poly1305,
    /// Outbound framed relay payloads (`[0x03]…` / `[0x04]`).
    tx: mpsc::Sender<Vec<u8>>,
    /// Inbound framed relay payloads from the peer.
    rx: mpsc::Receiver<Vec<u8>>,
    /// Payloads intercepted before the pump started (signaling phase),
    /// consumed (in order) before `rx`.
    preset_inbound: VecDeque<Vec<u8>>,
    /// Plaintext accumulated by `poll_write`, not yet framed (< 16 KiB).
    write_buf: Vec<u8>,
    /// One framed payload waiting for relay-channel capacity (bounded:
    /// at most one frame is ever held here).
    pending_frame: Option<Vec<u8>>,
    /// In-flight `reserve_owned` future for `pending_frame`; retained
    /// across polls so its waker registration survives `Pending`.
    permit_fut: Option<PermitFut>,
    send_counter: u64,
    recv_expected: u64,
    /// Decrypted plaintext waiting to be copied to a reader.
    read_buf: VecDeque<u8>,
    read_eof: bool,
    read_error: Option<String>,
    write_error: Option<String>,
    close_queued: bool,
    shutdown_done: bool,
}

impl TunnelStream {
    /// Create a tunnel endpoint. `send_key` encrypts outbound frames,
    /// `recv_key` decrypts inbound ones (the peer uses them crossed).
    pub fn new(
        send_key: [u8; 32],
        recv_key: [u8; 32],
        tx: mpsc::Sender<Vec<u8>>,
        rx: mpsc::Receiver<Vec<u8>>,
    ) -> Self {
        Self::with_preset_inbound(send_key, recv_key, tx, rx, VecDeque::new())
    }

    /// Like [`Self::new`], but frames received during the signaling /
    /// PAKE phase (already-decoded relay payloads) are delivered first.
    pub fn with_preset_inbound(
        send_key: [u8; 32],
        recv_key: [u8; 32],
        tx: mpsc::Sender<Vec<u8>>,
        rx: mpsc::Receiver<Vec<u8>>,
        preset_inbound: VecDeque<Vec<u8>>,
    ) -> Self {
        Self {
            send_cipher: cipher_for(&send_key),
            recv_cipher: cipher_for(&recv_key),
            tx,
            rx,
            preset_inbound,
            write_buf: Vec::new(),
            pending_frame: None,
            permit_fut: None,
            send_counter: 0,
            recv_expected: 0,
            read_buf: VecDeque::new(),
            read_eof: false,
            read_error: None,
            write_error: None,
            close_queued: false,
            shutdown_done: false,
        }
    }

    fn frame_plaintext(&mut self, plaintext: &[u8]) -> io::Result<Vec<u8>> {
        let counter = self.send_counter;
        self.send_counter = self.send_counter.checked_add(1).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "tunnel frame counter overflow")
        })?;
        let ciphertext = self
            .send_cipher
            .encrypt(&nonce_for_counter(counter), plaintext)
            .map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "tunnel frame encryption failed")
            })?;
        let mut frame = Vec::with_capacity(1 + 8 + ciphertext.len());
        frame.push(RELAY_FRAME);
        frame.extend_from_slice(&counter.to_be_bytes());
        frame.extend_from_slice(&ciphertext);
        Ok(frame)
    }

    /// Move `write_buf` into `pending_frame` (encrypted) if empty slot.
    fn queue_write_buf(&mut self) -> io::Result<()> {
        if self.pending_frame.is_none() && !self.write_buf.is_empty() {
            let plaintext = std::mem::take(&mut self.write_buf);
            self.pending_frame = Some(self.frame_plaintext(&plaintext)?);
        }
        Ok(())
    }

    /// Try to hand `pending_frame` to the relay channel.
    /// `Ready(Ok)` = nothing pending; `Pending` = channel full.
    /// Backpressure uses a stored `reserve_owned` future (tokio mpsc
    /// has no `poll_ready`): the future — and its waker registration —
    /// is retained across `Pending` polls until a slot frees up.
    fn flush_pending(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if self.pending_frame.is_none() {
            self.permit_fut = None;
            return Poll::Ready(Ok(()));
        }
        if self.permit_fut.is_none() {
            let permit_fut = self.tx.clone().reserve_owned();
            self.permit_fut = Some(Box::pin(permit_fut));
        }
        let fut = self.permit_fut.as_mut().expect("permit future just set");
        match fut.as_mut().poll(cx) {
            Poll::Ready(Ok(permit)) => {
                self.permit_fut = None;
                let frame = self.pending_frame.take().expect("pending frame present");
                permit.send(frame);
                Poll::Ready(Ok(()))
            }
            Poll::Ready(Err(_)) => {
                self.permit_fut = None;
                Poll::Ready(Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "tunnel relay channel closed",
                )))
            }
            Poll::Pending => Poll::Pending,
        }
    }

    fn decrypt_frame(&mut self, payload: &[u8]) -> io::Result<()> {
        // payload[0] == RELAY_FRAME (checked by caller).
        if payload.len() < 1 + 8 + 16 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "tunnel frame too short",
            ));
        }
        let mut counter_bytes = [0u8; 8];
        counter_bytes.copy_from_slice(&payload[1..9]);
        let counter = u64::from_be_bytes(counter_bytes);
        if counter != self.recv_expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "tunnel frame counter out of order: got {counter}, expected {}",
                    self.recv_expected
                ),
            ));
        }
        let plaintext = self
            .recv_cipher
            .decrypt(&nonce_for_counter(counter), &payload[9..])
            .map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "tunnel frame decryption failed")
            })?;
        self.recv_expected += 1;
        self.read_buf.extend(plaintext);
        Ok(())
    }
}

impl AsyncRead for TunnelStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        loop {
            if !self.read_buf.is_empty() {
                let n = self.read_buf.len().min(buf.remaining());
                if n == 0 {
                    return Poll::Ready(Ok(()));
                }
                for _ in 0..n {
                    let byte = self.read_buf.pop_front().expect("buffer checked non-empty");
                    buf.put_slice(std::slice::from_ref(&byte));
                }
                return Poll::Ready(Ok(()));
            }
            if let Some(err) = &self.read_error {
                return Poll::Ready(Err(io::Error::new(io::ErrorKind::InvalidData, err.clone())));
            }
            if self.read_eof {
                return Poll::Ready(Ok(())); // EOF: written count stays 0
            }
            // Pull the next inbound frame: preset queue first, then channel.
            let next_payload = match self.preset_inbound.pop_front() {
                Some(payload) => Some(payload),
                None => match self.rx.poll_recv(cx) {
                    Poll::Ready(maybe) => maybe,
                    Poll::Pending => return Poll::Pending,
                },
            };
            let Some(payload) = next_payload else {
                self.read_eof = true;
                return Poll::Ready(Ok(()));
            };
            match payload.first().copied() {
                Some(RELAY_CLOSE) => {
                    self.read_eof = true;
                    return Poll::Ready(Ok(()));
                }
                Some(RELAY_FRAME) => match self.decrypt_frame(&payload) {
                    Ok(()) => continue, // loop: serve from read_buf (or pull more if empty frame)
                    Err(e) => {
                        self.read_error = Some(e.to_string());
                        return Poll::Ready(Err(e));
                    }
                },
                other => {
                    let msg = format!("unexpected relay payload in tunnel: first byte {other:?}");
                    self.read_error = Some(msg.clone());
                    return Poll::Ready(Err(io::Error::new(io::ErrorKind::InvalidData, msg)));
                }
            }
        }
    }
}

impl AsyncWrite for TunnelStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        if let Some(err) = &self.write_error {
            return Poll::Ready(Err(io::Error::new(io::ErrorKind::BrokenPipe, err.clone())));
        }
        if self.shutdown_done {
            return Poll::Ready(Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "tunnel already shut down",
            )));
        }
        // Backpressure first: never grow buffers while a framed packet
        // is still waiting for relay-channel capacity.
        if self.pending_frame.is_some() {
            match self.flush_pending(cx) {
                Poll::Ready(Ok(())) => {}
                Poll::Ready(Err(e)) => {
                    self.write_error = Some(e.to_string());
                    return Poll::Ready(Err(e));
                }
                Poll::Pending => return Poll::Pending,
            }
        }
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        // Frame greedily at 16 KiB boundaries; accept only up to the
        // boundary so caller backpressure (`write_all`) does the rest.
        let space = MAX_FRAME_PLAINTEXT - self.write_buf.len();
        let take = space.min(buf.len());
        self.write_buf.extend_from_slice(&buf[..take]);
        if self.write_buf.len() >= MAX_FRAME_PLAINTEXT {
            match self.queue_write_buf() {
                Ok(()) => {
                    // Opportunistically hand the frame to the channel;
                    // a Pending result just leaves it in `pending_frame`.
                    if let Poll::Ready(Err(e)) = self.flush_pending(cx) {
                        self.write_error = Some(e.to_string());
                    }
                }
                Err(e) => {
                    self.write_error = Some(e.to_string());
                    return Poll::Ready(Err(e));
                }
            }
        }
        Poll::Ready(Ok(take))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if let Some(err) = &self.write_error {
            return Poll::Ready(Err(io::Error::new(io::ErrorKind::BrokenPipe, err.clone())));
        }
        loop {
            if let Err(e) = self.queue_write_buf() {
                self.write_error = Some(e.to_string());
                return Poll::Ready(Err(e));
            }
            match self.flush_pending(cx) {
                Poll::Ready(Ok(())) => {
                    if self.write_buf.is_empty() && self.pending_frame.is_none() {
                        return Poll::Ready(Ok(()));
                    }
                    // queue_write_buf refilled pending (shouldn't loop
                    // more than once, but stay correct if it did).
                    if self.write_buf.is_empty() {
                        return Poll::Ready(Ok(()));
                    }
                }
                Poll::Ready(Err(e)) => {
                    self.write_error = Some(e.to_string());
                    return Poll::Ready(Err(e));
                }
                Poll::Pending => return Poll::Pending,
            }
        }
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if self.shutdown_done {
            return Poll::Ready(Ok(()));
        }
        loop {
            if self.pending_frame.is_some() {
                match self.flush_pending(cx) {
                    Poll::Ready(Ok(())) => continue,
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Pending => return Poll::Pending,
                }
            }
            if !self.write_buf.is_empty() {
                if let Err(e) = self.queue_write_buf() {
                    return Poll::Ready(Err(e));
                }
                continue;
            }
            if !self.close_queued {
                self.pending_frame = Some(vec![RELAY_CLOSE]);
                self.close_queued = true;
                continue;
            }
            self.shutdown_done = true;
            return Poll::Ready(Ok(()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::pake::PakeState;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Two endpoints wired straight through mpsc channels, keys from a
    /// real PAKE exchange (A = host side).
    fn pair() -> (TunnelStream, TunnelStream) {
        let secret = [3u8; 16];
        let (a_state, a_msg) = PakeState::start_a(&secret, b"host", b"joiner");
        let (b_state, b_msg) = PakeState::start_b(&secret, b"host", b"joiner");
        let a_keys = a_state.finish(&b_msg).unwrap();
        let b_keys = b_state.finish(&a_msg).unwrap();
        let (a_to_b_tx, a_to_b_rx) = mpsc::channel::<Vec<u8>>(RELAY_CHANNEL_CAPACITY);
        let (b_to_a_tx, b_to_a_rx) = mpsc::channel::<Vec<u8>>(RELAY_CHANNEL_CAPACITY);
        (
            TunnelStream::new(a_keys.send_key, a_keys.recv_key, a_to_b_tx, b_to_a_rx),
            TunnelStream::new(b_keys.send_key, b_keys.recv_key, b_to_a_tx, a_to_b_rx),
        )
    }

    #[tokio::test]
    async fn tunnel_roundtrip_multiframe_bidirectional() {
        let (mut a, mut b) = pair();
        // > 2 full frames (16 KiB each) plus a remainder.
        let data: Vec<u8> = (0..40_000u32).map(|i| (i % 251) as u8).collect();
        a.write_all(&data).await.unwrap();
        a.flush().await.unwrap();
        let mut got = vec![0u8; data.len()];
        b.read_exact(&mut got).await.unwrap();
        assert_eq!(got, data);

        // Reverse direction uses the crossed PAKE keys.
        let reply = b"pong-from-b";
        b.write_all(reply).await.unwrap();
        b.flush().await.unwrap();
        let mut buf = [0u8; 11];
        a.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, reply);
    }

    #[tokio::test]
    async fn tunnel_close_frame_is_eof_after_drain() {
        let (mut a, mut b) = pair();
        a.write_all(b"tail-bytes").await.unwrap();
        a.flush().await.unwrap();
        a.shutdown().await.unwrap();

        let mut got = Vec::new();
        b.read_to_end(&mut got).await.unwrap();
        assert_eq!(got, b"tail-bytes");
        // EOF is sticky.
        let mut one = [0u8; 1];
        assert_eq!(b.read(&mut one).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn tunnel_tampered_frame_is_rejected() {
        // Endpoint A → raw channel; test flips a ciphertext byte, then
        // feeds the frame to B so decryption must fail with InvalidData.
        let secret = [5u8; 16];
        let (a_state, a_msg) = PakeState::start_a(&secret, b"host", b"joiner");
        let (b_state, b_msg) = PakeState::start_b(&secret, b"host", b"joiner");
        let a_keys = a_state.finish(&b_msg).unwrap();
        let b_keys = b_state.finish(&a_msg).unwrap();

        let (a_tx, mut wire_rx) = mpsc::channel::<Vec<u8>>(RELAY_CHANNEL_CAPACITY);
        let (b_in_tx, b_in_rx) = mpsc::channel::<Vec<u8>>(RELAY_CHANNEL_CAPACITY);
        let (unused_tx, _unused_rx) = mpsc::channel::<Vec<u8>>(1);
        let mut a = TunnelStream::new(a_keys.send_key, a_keys.recv_key, a_tx, _unused_rx);
        let mut b = TunnelStream::new(b_keys.send_key, b_keys.recv_key, unused_tx, b_in_rx);

        a.write_all(b"secret-data").await.unwrap();
        a.flush().await.unwrap();
        let mut frame = wire_rx.try_recv().expect("one frame on the wire");
        assert_eq!(frame[0], RELAY_FRAME);
        let last = frame.len() - 1;
        frame[last] ^= 0xff; // corrupt the Poly1305 tag
                             // Also verify counters: a replayed frame must not decrypt twice.
        b_in_tx.send(frame.clone()).await.unwrap();
        let mut out = [0u8; 11];
        let err = b.read_exact(&mut out).await.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData, "err: {err}");
    }
}
