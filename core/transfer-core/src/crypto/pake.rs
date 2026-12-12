//! SPAKE2 pairing + key confirmation (P3 Phase 1, docs/14 D6/D7).
//!
//! Wire shapes (relayed as opaque payloads by signaling, first byte is
//! the relay classifier owned by `crate::signaling` / `crate::transfer`):
//! `0x01 || spake2_msg` in each direction, then `0x02 || tag` in each
//! direction. This module is the pure (synchronous) state machine; the
//! async relay exchange driver lives in `transfer.rs`.
//!
//! Pinned derivation (server/CLI must match byte-for-byte):
//! - Group: RustCrypto `spake2` 0.4.0 `Ed25519Group`, fixed parameters
//!   from the crate (never peer-supplied).
//! - Role A = host/receiver (`start_a`), role B = joiner/sender
//!   (`start_b`); SPAKE2 identities are the two `device_id` strings.
//! - `K` = the 32-byte output of `Spake2::finish`.
//! - Transcript `th = SHA256(a_msg || b_msg)` over the full SPAKE2
//!   messages (side byte + 32-byte element) in A-then-B order.
//! - Confirm keys: `Kc_a = HKDF-SHA256(K, info = "easytransfer-wan-v1-confirm-a" || th)`
//!   (32 bytes), `Kc_b` likewise with `-confirm-b`.
//! - Tags: `tag_a = HMAC-SHA256(Kc_a, "confirm-a" || th)`,
//!   `tag_b = HMAC-SHA256(Kc_b, "confirm-b" || th)`.
//! - Session material: `Kb = HKDF-SHA256(K, info = "easytransfer-wan-v1" || th)`
//!   expanded to 64 bytes. A-side send = `Kb[0..32]`, recv = `Kb[32..64]`;
//!   B-side reversed. These keys carry the ChaCha20-Poly1305 tunnel.

use anyhow::bail;
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};
use spake2::{Ed25519Group, Spake2};
use subtle::ConstantTimeEq;

/// Which side of the SPAKE2 exchange this device plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PakeRole {
    /// Host / receiver (`start_a`, identity A).
    A,
    /// Joiner / sender (`start_b`, identity B).
    B,
}

/// One PAKE participant, before the peer message arrives.
pub struct PakeState {
    inner: Spake2<Ed25519Group>,
    role: PakeRole,
    own_msg: Vec<u8>,
}

/// Output of a finished SPAKE2 exchange: tunnel keys plus the
/// confirmation tags both sides must exchange before any application
/// byte (manifest, TLS ClientHello, …) is sent.
#[derive(Debug, Clone)]
pub struct PakeKeys {
    /// ChaCha20-Poly1305 key for frames this side sends.
    pub send_key: [u8; 32],
    /// ChaCha20-Poly1305 key for frames this side receives.
    pub recv_key: [u8; 32],
    /// This side's confirmation tag, to send to the peer (`0x02` payload).
    pub own_tag: [u8; 32],
    /// The tag this side expects the peer to send.
    pub peer_tag: [u8; 32],
}

fn hkdf_expand(ikm: &[u8], info: &[u8], out: &mut [u8]) -> anyhow::Result<()> {
    let hkdf = Hkdf::<Sha256>::new(None, ikm);
    hkdf.expand(info, out)
        .map_err(|e| anyhow::anyhow!("hkdf expand failed: {e}"))
}

fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key length");
    for part in parts {
        mac.update(part);
    }
    let out = mac.finalize().into_bytes();
    let mut tag = [0u8; 32];
    tag.copy_from_slice(&out);
    tag
}

impl PakeState {
    /// Start as role A (host). `id_a` must be A's device_id bytes and
    /// `id_b` B's device_id bytes (both sides must agree on the order).
    /// Returns the state and the message to send (`0x01` payload body).
    pub fn start_a(password: &[u8], id_a: &[u8], id_b: &[u8]) -> (Self, Vec<u8>) {
        let (inner, msg) = Spake2::<Ed25519Group>::start_a(
            &spake2::Password::new(password),
            &spake2::Identity::new(id_a),
            &spake2::Identity::new(id_b),
        );
        let own_msg = msg.clone();
        (
            Self {
                inner,
                role: PakeRole::A,
                own_msg,
            },
            msg,
        )
    }

    /// Start as role B (joiner). `id_a` must be the host's device_id
    /// bytes and `id_b` this side's device_id bytes.
    pub fn start_b(password: &[u8], id_a: &[u8], id_b: &[u8]) -> (Self, Vec<u8>) {
        let (inner, msg) = Spake2::<Ed25519Group>::start_b(
            &spake2::Password::new(password),
            &spake2::Identity::new(id_a),
            &spake2::Identity::new(id_b),
        );
        let own_msg = msg.clone();
        (
            Self {
                inner,
                role: PakeRole::B,
                own_msg,
            },
            msg,
        )
    }

    /// Role this state plays.
    pub fn role(&self) -> PakeRole {
        self.role
    }

    /// This side's SPAKE2 message (same bytes returned by `start_*`).
    pub fn message(&self) -> &[u8] {
        &self.own_msg
    }

    /// Consume the peer's SPAKE2 message and derive session material.
    /// Does not yet authenticate the peer: the caller must exchange the
    /// `0x02` confirmation tags and call [`verify_peer_tag`] before
    /// using `send_key`/`recv_key` for anything.
    pub fn finish(self, peer_msg: &[u8]) -> anyhow::Result<PakeKeys> {
        let (a_msg, b_msg) = match self.role {
            PakeRole::A => (self.own_msg.as_slice(), peer_msg),
            PakeRole::B => (peer_msg, self.own_msg.as_slice()),
        };
        let mut transcript_hasher = Sha256::new();
        transcript_hasher.update(a_msg);
        transcript_hasher.update(b_msg);
        let th: [u8; 32] = transcript_hasher.finalize().into();

        let shared = self
            .inner
            .finish(peer_msg)
            .map_err(|e| anyhow::anyhow!("spake2 finish (peer message rejected): {e:?}"))?;
        anyhow::ensure!(
            shared.len() == 32,
            "spake2 shared secret has unexpected length"
        );

        let derive_info = |label: &[u8], out: &mut [u8]| -> anyhow::Result<()> {
            let mut info = Vec::with_capacity(label.len() + th.len());
            info.extend_from_slice(label);
            info.extend_from_slice(&th);
            hkdf_expand(&shared, &info, out)
        };

        let mut kc_a = [0u8; 32];
        let mut kc_b = [0u8; 32];
        derive_info(b"easytransfer-wan-v1-confirm-a", &mut kc_a)?;
        derive_info(b"easytransfer-wan-v1-confirm-b", &mut kc_b)?;
        let tag_a = hmac_sha256(&kc_a, &[b"confirm-a", &th]);
        let tag_b = hmac_sha256(&kc_b, &[b"confirm-b", &th]);

        let mut kb = [0u8; 64];
        derive_info(b"easytransfer-wan-v1", &mut kb)?;

        let (send_key, recv_key, own_tag, peer_tag) = match self.role {
            PakeRole::A => {
                let mut s = [0u8; 32];
                let mut r = [0u8; 32];
                s.copy_from_slice(&kb[..32]);
                r.copy_from_slice(&kb[32..]);
                (s, r, tag_a, tag_b)
            }
            PakeRole::B => {
                let mut s = [0u8; 32];
                let mut r = [0u8; 32];
                s.copy_from_slice(&kb[32..]);
                r.copy_from_slice(&kb[..32]);
                (s, r, tag_b, tag_a)
            }
        };
        Ok(PakeKeys {
            send_key,
            recv_key,
            own_tag,
            peer_tag,
        })
    }
}

/// Constant-time check of the peer's confirmation tag. Any mismatch
/// (wrong secret, MITM, corrupted frame) is exactly
/// `Err("pake confirmation failed")`.
pub fn verify_peer_tag(keys: &PakeKeys, peer_tag: &[u8]) -> anyhow::Result<()> {
    let ok: bool = peer_tag.len() == 32 && bool::from(peer_tag.ct_eq(&keys.peer_tag[..]));
    if !ok {
        bail!("pake confirmation failed");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: [u8; 16] = [7u8; 16];
    const ID_A: &[u8] = b"host-device-id";
    const ID_B: &[u8] = b"joiner-device-id";

    fn exchange(secret_b: &[u8]) -> (PakeKeys, PakeKeys) {
        let (a_state, a_msg) = PakeState::start_a(&SECRET, ID_A, ID_B);
        let (b_state, b_msg) = PakeState::start_b(secret_b, ID_A, ID_B);
        let a_keys = a_state.finish(&b_msg).expect("A finish");
        let b_keys = b_state.finish(&a_msg).expect("B finish");
        (a_keys, b_keys)
    }

    #[test]
    fn pake_happy_path_keys_and_tags_agree() {
        let (a, b) = exchange(&SECRET);
        // Crossed tunnel keys: A's send is B's recv and vice versa.
        assert_eq!(a.send_key, b.recv_key);
        assert_eq!(a.recv_key, b.send_key);
        assert_ne!(a.send_key, a.recv_key);
        // Each side's own tag is exactly the peer's expected tag.
        assert_eq!(a.own_tag, b.peer_tag);
        assert_eq!(b.own_tag, a.peer_tag);
        verify_peer_tag(&a, &b.own_tag).expect("A verifies B tag");
        verify_peer_tag(&b, &a.own_tag).expect("B verifies A tag");
        // Tags differ by role (no reflection).
        assert_ne!(a.own_tag, b.own_tag);
    }

    #[test]
    fn pake_wrong_secret_fails_confirmation() {
        let (a, b) = exchange(&[9u8; 16]);
        // Wrong password: SPAKE2 still "finishes" but derives a
        // different key, so the prestigious confirmation tags differ.
        let err_a = verify_peer_tag(&a, &b.own_tag).unwrap_err();
        assert!(
            format!("{err_a:#}").contains("pake confirmation failed"),
            "got: {err_a:#}"
        );
        let err_b = verify_peer_tag(&b, &a.own_tag).unwrap_err();
        assert!(
            format!("{err_b:#}").contains("pake confirmation failed"),
            "got: {err_b:#}"
        );
        // Truncated / garbage tags fail the same way, never panic.
        assert!(verify_peer_tag(&a, b"short").is_err());
        assert!(verify_peer_tag(&a, &[0u8; 32]).is_err());
    }

    #[test]
    fn pake_identity_mismatch_fails_confirmation() {
        // B uses swapped identity strings: keys must not agree.
        let (a_state, a_msg) = PakeState::start_a(&SECRET, ID_A, ID_B);
        let (b_state, b_msg) = PakeState::start_b(&SECRET, ID_B, ID_A);
        let a = a_state.finish(&b_msg).expect("A finish");
        let b = b_state.finish(&a_msg).expect("B finish");
        assert!(verify_peer_tag(&a, &b.own_tag).is_err());
        assert!(verify_peer_tag(&b, &a.own_tag).is_err());
    }
}
