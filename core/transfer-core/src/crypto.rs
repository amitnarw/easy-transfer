//! Device identity, mTLS pinning verifiers, and the trusted-device store
//! (P3 Phase 0, docs/14-p3-wan-design.md decisions D1–D4, D9, D10).
//!
//! One Ed25519 identity per device, generated once by `load_or_create`
//! and persisted as `<data_dir>/identity_v1.bin`:
//! `b"ETID1" || mode:u8 || seed_blob_len:u32 LE || seed_blob ||
//! cert_len:u32 LE || cert_der`, where mode 0 = raw 32-byte seed and
//! mode 1 = DPAPI (Current-User) wrapped seed (Windows only).
//! A corrupt existing file fails closed — we never silently regenerate
//! an identity, because that would silently change the fingerprint
//! peers have pinned/trusted.

use anyhow::{bail, Context};
#[cfg(windows)]
use anyhow::ensure;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use subtle::ConstantTimeEq;
use zeroize::Zeroize;

pub mod pake;
pub mod wordlist;

pub(crate) const ALPN: &[u8] = b"easytransfer/v1";
const IDENTITY_MAGIC: &[u8; 5] = b"ETID1";
const IDENTITY_FILE: &str = "identity_v1.bin";
const TRUST_FILE: &str = "trusted_v2.json";

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest.iter() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Fingerprint of a certificate: lowercase hex of SHA-256 over its DER.
pub(crate) fn fingerprint_of_cert(cert_der: &[u8]) -> String {
    sha256_hex(cert_der)
}

fn b64url_no_pad(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Write `bytes` to `path` atomically (tmp file in same dir + rename),
/// best-effort owner-only permissions on Unix.
fn write_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)
        .with_context(|| format!("creating directory {}", dir.display()))?;
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let tmp = dir.join(format!(".{file_name}.tmp{}", std::process::id()));
    std::fs::write(&tmp, bytes).with_context(|| format!("writing {}", tmp.display()))?;
    set_owner_only(&tmp);
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e).with_context(|| format!("renaming {} -> {}", tmp.display(), path.display()));
    }
    Ok(())
}

#[cfg(unix)]
fn set_owner_only(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn set_owner_only(_path: &Path) {}

// ---------- minimal DER walking (SPKI pubkey extraction) ----------

struct Tlv<'a> {
    tag: u8,
    content: &'a [u8],
    rest: &'a [u8],
}

fn read_tlv(input: &[u8]) -> Option<Tlv<'_>> {
    if input.len() < 2 {
        return None;
    }
    let tag = input[0];
    let first_len = input[1];
    let (len, header) = if first_len < 0x80 {
        (first_len as usize, 2usize)
    } else {
        let n = (first_len & 0x7f) as usize;
        if n == 0 || n > 4 || input.len() < 2 + n {
            return None;
        }
        let mut len = 0usize;
        for &b in &input[2..2 + n] {
            len = (len << 8) | b as usize;
        }
        (len, 2 + n)
    };
    let end = header.checked_add(len)?;
    if input.len() < end {
        return None;
    }
    Some(Tlv {
        tag,
        content: &input[header..end],
        rest: &input[end..],
    })
}

fn tlv_children(content: &[u8]) -> Option<Vec<Tlv<'_>>> {
    let mut out = Vec::new();
    let mut rest = content;
    while !rest.is_empty() {
        let tlv = read_tlv(rest)?;
        rest = tlv.rest;
        out.push(tlv);
    }
    Some(out)
}

/// Extract the raw 32-byte Ed25519 public key from a certificate's
/// SubjectPublicKeyInfo, verifying the algorithm OID is Ed25519
/// (1.3.101.112). Returns `None` for anything malformed / non-Ed25519.
pub(crate) fn ed25519_pubkey_from_cert(cert_der: &[u8]) -> Option<[u8; 32]> {
    let outer = read_tlv(cert_der)?;
    if outer.tag != 0x30 || !outer.rest.is_empty() {
        return None;
    }
    let outer_children = tlv_children(outer.content)?;
    let tbs = outer_children.first()?;
    if tbs.tag != 0x30 {
        return None;
    }
    let tbs_children = tlv_children(tbs.content)?;
    // [0] EXPLICIT version (optional, present in v3 certs), then
    // serial, signature alg, issuer, validity, subject, SPKI.
    let idx = if !tbs_children.is_empty() && tbs_children[0].tag == 0xa0 {
        1
    } else {
        0
    };
    let spki = tbs_children.get(idx + 5)?;
    if spki.tag != 0x30 {
        return None;
    }
    let spki_children = tlv_children(spki.content)?;
    if spki_children.len() != 2 {
        return None;
    }
    let alg_children = tlv_children(spki_children[0].content)?;
    let oid = alg_children.first()?;
    // OID 1.3.101.112 DER content bytes.
    if oid.tag != 0x06 || oid.content != [0x2b, 0x65, 0x70] {
        return None;
    }
    let bit_string = spki_children[1].content;
    // BIT STRING: first byte = number of unused bits (must be 0).
    if bit_string.len() != 33 || bit_string[0] != 0 {
        return None;
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&bit_string[1..]);
    Some(key)
}

// ---------- identity ----------

#[derive(Clone)]
struct IdentityInner {
    fingerprint: String,
    device_id: String,
    public_key: [u8; 32],
    cert_der: Vec<u8>,
    key_der: Vec<u8>,
}

impl std::fmt::Debug for IdentityInner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IdentityInner")
            .field("fingerprint", &self.fingerprint)
            .field("device_id", &self.device_id)
            .field("cert_der", &format!("[{} bytes]", self.cert_der.len()))
            .field("key_der", &"[redacted]")
            .finish()
    }
}

/// One device's Ed25519 identity: a self-signed X.509 certificate plus
/// the matching private key, persisted under a caller-provided data dir.
/// Cheap to clone (the expensive material lives behind an `Arc`).
#[derive(Clone)]
pub struct Identity {
    inner: Arc<IdentityInner>,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Identity")
            .field("fingerprint", &self.inner.fingerprint)
            .field("device_id", &self.inner.device_id)
            .finish()
    }
}

impl Identity {
    fn from_parts(cert_der: Vec<u8>, key_der: Vec<u8>, pubkey: &[u8; 32]) -> Self {
        let fingerprint = fingerprint_of_cert(&cert_der);
        let device_id = b64url_no_pad(&Sha256::digest(pubkey));
        Self {
            inner: Arc::new(IdentityInner {
                fingerprint,
                device_id,
                public_key: *pubkey,
                cert_der,
                key_der,
            }),
        }
    }

    /// Load the persisted identity from `data_dir`, creating (and
    /// persisting) a fresh one if none exists yet. `data_dir` is
    /// created if needed. A corrupt existing file is an error
    /// (fail closed, never silently regenerate).
    pub fn load_or_create(data_dir: &Path) -> anyhow::Result<Identity> {
        std::fs::create_dir_all(data_dir)
            .with_context(|| format!("creating data dir {}", data_dir.display()))?;
        let path = data_dir.join(IDENTITY_FILE);
        if path.exists() {
            return Self::load_from(&path);
        }

        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed)
            .map_err(|e| anyhow::anyhow!("OS RNG failed while generating identity seed: {e}"))?;
        let signing = ed25519_dalek::SigningKey::from_bytes(&seed);
        let pubkey = *signing.verifying_key().as_bytes();
        let key_der = pkcs8_der(&signing)?;
        let cert_der = make_cert(&key_der)?;
        let (mode, seed_blob) = protect_seed(&seed)?;

        let mut bytes = Vec::with_capacity(5 + 1 + 4 + seed_blob.len() + 4 + cert_der.len());
        bytes.extend_from_slice(IDENTITY_MAGIC);
        bytes.push(mode);
        bytes.extend_from_slice(&(seed_blob.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&seed_blob);
        bytes.extend_from_slice(&(cert_der.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&cert_der);
        write_atomic(&path, &bytes)
            .with_context(|| format!("persisting identity to {}", path.display()))?;

        let identity = Self::from_parts(cert_der, key_der, &pubkey);
        seed.zeroize();
        Ok(identity)
    }

    fn load_from(path: &Path) -> anyhow::Result<Identity> {
        let bytes = std::fs::read(path)
            .with_context(|| format!("reading identity file {}", path.display()))?;
        let corrupt =
            |why: &str| anyhow::anyhow!("corrupt identity file {}: {why}", path.display());

        if bytes.len() < 6 || &bytes[..5] != IDENTITY_MAGIC {
            return Err(corrupt("bad magic"));
        }
        let mode = bytes[5];
        if mode > 1 {
            return Err(corrupt("unknown mode"));
        }
        let mut off = 6usize;
        let take_u32 = |bytes: &[u8], off: &mut usize| -> anyhow::Result<u32> {
            if bytes.len() < *off + 4 {
                return Err(corrupt("truncated length"));
            }
            let v = u32::from_le_bytes(bytes[*off..*off + 4].try_into().unwrap());
            *off += 4;
            Ok(v)
        };
        let seed_len = take_u32(&bytes, &mut off)? as usize;
        if bytes.len() < off + seed_len {
            return Err(corrupt("truncated seed blob"));
        }
        let seed_blob = bytes[off..off + seed_len].to_vec();
        off += seed_len;
        let cert_len = take_u32(&bytes, &mut off)? as usize;
        if bytes.len() != off + cert_len {
            return Err(corrupt("truncated or trailing bytes after certificate"));
        }
        let cert_der = bytes[off..].to_vec();
        if cert_der.is_empty() {
            return Err(corrupt("empty certificate"));
        }

        let mut seed_vec = unprotect_seed(mode, &seed_blob)
            .with_context(|| format!("unprotecting identity seed in {}", path.display()))?;
        if seed_vec.len() != 32 {
            seed_vec.zeroize();
            return Err(corrupt("seed is not 32 bytes"));
        }
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&seed_vec);
        seed_vec.zeroize();

        let signing = ed25519_dalek::SigningKey::from_bytes(&seed);
        let pubkey = *signing.verifying_key().as_bytes();
        // Fail closed if the persisted cert does not belong to the
        // persisted key (corruption / tampering / mismatched pair).
        let cert_pubkey = ed25519_pubkey_from_cert(&cert_der)
            .ok_or_else(|| corrupt("certificate has no Ed25519 SPKI"))?;
        let pubkey_matches: bool = cert_pubkey.as_slice().ct_eq(pubkey.as_slice()).into();
        if !pubkey_matches {
            seed.zeroize();
            return Err(corrupt("certificate public key does not match seed"));
        }
        let key_der = pkcs8_der(&signing)?;
        seed.zeroize();
        Ok(Self::from_parts(cert_der, key_der, &pubkey))
    }

    /// Lowercase hex SHA-256 of the certificate DER (64 chars).
    pub fn fingerprint(&self) -> &str {
        &self.inner.fingerprint
    }

    /// Base64url (no padding) of SHA-256 over the raw 32-byte Ed25519
    /// public key. Used for signaling routing.
    pub fn device_id(&self) -> String {
        self.inner.device_id.clone()
    }

    /// Raw 32-byte Ed25519 public key bytes (the SPKI point, without
    /// DER framing). Sent as standard base64 in signaling `register`
    /// messages so the server can verify the registration signature.
    pub fn public_key_bytes(&self) -> [u8; 32] {
        self.inner.public_key
    }

    /// Sign `msg` with this device's Ed25519 key (64-byte signature).
    /// Used for the signaling register challenge-response; the key is
    /// re-derived from the stored PKCS#8 private-key DER on each call
    /// so no long-lived signing-key copy is held in `IdentityInner`.
    pub(crate) fn sign_message(&self, msg: &[u8]) -> anyhow::Result<[u8; 64]> {
        use ed25519_dalek::pkcs8::DecodePrivateKey;
        use ed25519_dalek::Signer as _;
        let signing = ed25519_dalek::SigningKey::from_pkcs8_der(&self.inner.key_der)
            .context("decoding identity signing key for signaling signature")?;
        let sig = signing
            .try_sign(msg)
            .map_err(|e| anyhow::anyhow!("signing signaling message failed: {e}"))?;
        Ok(sig.to_bytes())
    }

    /// Derive the iroh `SecretKey` for this identity (P3 Phase 3
    /// direct transport, docs/15): iroh's key format is exactly our
    /// 32-byte Ed25519 seed, so the endpoint id *is* our public key.
    /// The seed never leaves `transfer-core`; the returned key is
    /// handed straight to the endpoint builder by `crate::direct`.
    #[cfg(feature = "direct-iroh")]
    pub(crate) fn iroh_secret_key(&self) -> anyhow::Result<iroh::SecretKey> {
        use ed25519_dalek::pkcs8::DecodePrivateKey;
        let signing = ed25519_dalek::SigningKey::from_pkcs8_der(&self.inner.key_der)
            .context("decoding identity signing key for iroh")?;
        let secret = iroh::SecretKey::from_bytes(&signing.to_bytes());
        debug_assert_eq!(secret.public().as_bytes(), &self.inner.public_key);
        Ok(secret)
    }

    /// Certificate DER bytes presented during the TLS handshake.
    pub fn cert_der(&self) -> &[u8] {
        &self.inner.cert_der
    }

    /// `(cert DER, PKCS#8 private-key DER)` for rustls configuration.
    pub fn cert_and_key_der(&self) -> (Vec<u8>, Vec<u8>) {
        (self.inner.cert_der.clone(), self.inner.key_der.clone())
    }
}

fn pkcs8_der(signing: &ed25519_dalek::SigningKey) -> anyhow::Result<Vec<u8>> {
    use ed25519_dalek::pkcs8::EncodePrivateKey;
    let doc = signing
        .to_pkcs8_der()
        .context("encoding Ed25519 signing key as PKCS#8 DER")?;
    Ok(doc.as_bytes().to_vec())
}

fn make_cert(key_der: &[u8]) -> anyhow::Result<Vec<u8>> {
    // rcgen 0.14 interop: build an rcgen KeyPair from the PKCS#8 DER
    // produced by ed25519-dalek, pinned to the Ed25519 signature
    // algorithm, then self-sign the parameter set with it.
    let key_pair = rcgen::KeyPair::from_pkcs8_der_and_sign_algo(
        &PrivatePkcs8KeyDer::from(key_der),
        &rcgen::PKCS_ED25519,
    )
    .context("rcgen: loading Ed25519 PKCS#8 key pair")?;
    let mut params = rcgen::CertificateParams::new(vec!["localhost".to_string()])
        .context("rcgen: building certificate params")?;
    let mut dn = rcgen::DistinguishedName::new();
    dn.push(rcgen::DnType::CommonName, "easytransfer");
    params.distinguished_name = dn;
    params.key_usages = vec![rcgen::KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![
        rcgen::ExtendedKeyUsagePurpose::ServerAuth,
        rcgen::ExtendedKeyUsagePurpose::ClientAuth,
    ];
    params.not_before = rcgen::date_time_ymd(2020, 1, 1);
    params.not_after = rcgen::date_time_ymd(2040, 1, 1);
    let cert = params
        .self_signed(&key_pair)
        .context("rcgen: signing self-signed certificate")?;
    Ok(cert.der().as_ref().to_vec())
}

// ---------- seed protection (DPAPI on Windows, raw elsewhere) ----------

#[cfg(windows)]
fn protect_seed(seed: &[u8]) -> anyhow::Result<(u8, Vec<u8>)> {
    Ok((1, dpapi_protect(seed)?))
}

#[cfg(not(windows))]
fn protect_seed(seed: &[u8]) -> anyhow::Result<(u8, Vec<u8>)> {
    Ok((0, seed.to_vec()))
}

#[cfg(windows)]
fn unprotect_seed(mode: u8, blob: &[u8]) -> anyhow::Result<Vec<u8>> {
    match mode {
        0 => Ok(blob.to_vec()),
        1 => dpapi_unprotect(blob),
        _ => bail!("unknown identity seed mode {mode}"),
    }
}

#[cfg(not(windows))]
fn unprotect_seed(mode: u8, blob: &[u8]) -> anyhow::Result<Vec<u8>> {
    match mode {
        0 => Ok(blob.to_vec()),
        1 => bail!("DPAPI-wrapped identity (mode 1) cannot be read on this platform"),
        _ => bail!("unknown identity seed mode {mode}"),
    }
}

#[cfg(windows)]
fn dpapi_protect(data: &[u8]) -> anyhow::Result<Vec<u8>> {
    use std::ptr;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    // SAFETY: input/outlive the call; output buffer is freed with
    // LocalFree below per DPAPI ownership rules.
    let ok = unsafe {
        CryptProtectData(
            &input,
            ptr::null(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 {
        let err = std::io::Error::last_os_error();
        bail!("CryptProtectData failed: {err}");
    }
    ensure!(
        !output.pbData.is_null(),
        "CryptProtectData returned null output"
    );
    let out = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    // SAFETY: pbData was allocated by CryptProtectData (LocalAlloc).
    unsafe {
        LocalFree(output.pbData as *mut core::ffi::c_void);
    }
    Ok(out)
}

#[cfg(windows)]
fn dpapi_unprotect(data: &[u8]) -> anyhow::Result<Vec<u8>> {
    use std::ptr;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    let mut descr: windows_sys::core::PWSTR = ptr::null_mut();
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            &mut descr,
            ptr::null(),
            ptr::null(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 {
        let err = std::io::Error::last_os_error();
        bail!("CryptUnprotectData failed: {err}");
    }
    ensure!(
        !output.pbData.is_null(),
        "CryptUnprotectData returned null output"
    );
    let out = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    // SAFETY: pbData and descr were allocated by CryptUnprotectData.
    unsafe {
        LocalFree(output.pbData as *mut core::ffi::c_void);
        if !descr.is_null() {
            LocalFree(descr as *mut core::ffi::c_void);
        }
    }
    Ok(out)
}

// ---------- trust store ----------

/// One trusted peer fingerprint. Serialized in `trusted_v2.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrustedRecord {
    pub fingerprint: String,
    pub alias: String,
    pub first_seen: i64,
    pub source: String,
}

/// Persistent set of trusted peer fingerprints (`trusted_v2.json` in
/// the data dir). A missing or corrupt file loads as empty.
#[derive(Debug, Clone)]
pub struct TrustStore {
    data_dir: PathBuf,
    records: Vec<TrustedRecord>,
}

impl TrustStore {
    /// Load `trusted_v2.json` from `data_dir`; missing/corrupt => empty.
    pub fn load(data_dir: &Path) -> anyhow::Result<TrustStore> {
        let path = data_dir.join(TRUST_FILE);
        let records = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<Vec<TrustedRecord>>(&bytes).unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            records,
        })
    }

    pub fn is_trusted(&self, fp: &str) -> bool {
        self.records
            .iter()
            .any(|r| r.fingerprint.eq_ignore_ascii_case(fp))
    }

    /// Insert or replace a record (`first_seen` = now, unix seconds)
    /// and persist atomically.
    pub fn trust(&mut self, fp: &str, alias: &str, source: &str) -> anyhow::Result<()> {
        let record = TrustedRecord {
            fingerprint: fp.to_string(),
            alias: alias.to_string(),
            first_seen: now_unix(),
            source: source.to_string(),
        };
        if let Some(existing) = self
            .records
            .iter_mut()
            .find(|r| r.fingerprint.eq_ignore_ascii_case(fp))
        {
            *existing = record;
        } else {
            self.records.push(record);
        }
        self.persist()
    }

    pub fn list(&self) -> Vec<TrustedRecord> {
        self.records.clone()
    }

    fn persist(&self) -> anyhow::Result<()> {
        let bytes =
            serde_json::to_vec_pretty(&self.records).context("serializing trusted device store")?;
        write_atomic(&self.data_dir.join(TRUST_FILE), &bytes)
    }
}

// ---------- TLS pinning verifiers ----------

fn record_fp(recorder: &Arc<Mutex<Option<String>>>, fp: String) {
    let mut slot = recorder
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *slot = Some(fp);
}

fn bad_encoding() -> rustls::Error {
    rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding)
}

/// Delegate TLS 1.3 handshake-signature verification to the ring
/// provider's algorithms against the presented certificate's SPKI.
/// Never returns `assertion()` without actually verifying.
#[allow(deprecated)] // ring::default_provider: classical-only provider is intentional (pinned)
fn delegate_verify_tls13(
    message: &[u8],
    cert: &CertificateDer<'_>,
    dss: &rustls::DigitallySignedStruct,
) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
    if dss.scheme != rustls::SignatureScheme::ED25519 {
        return Err(rustls::Error::General(
            "unsupported signature scheme (Ed25519 only)".into(),
        ));
    }
    let provider = rustls::crypto::ring::default_provider();
    rustls::crypto::verify_tls13_signature(
        message,
        cert,
        dss,
        &provider.signature_verification_algorithms,
    )
}

#[allow(deprecated)] // ring::default_provider: classical-only provider is intentional (pinned)
fn delegate_verify_tls12(
    message: &[u8],
    cert: &CertificateDer<'_>,
    dss: &rustls::DigitallySignedStruct,
) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
    if dss.scheme != rustls::SignatureScheme::ED25519 {
        return Err(rustls::Error::General(
            "unsupported signature scheme (Ed25519 only)".into(),
        ));
    }
    let provider = rustls::crypto::ring::default_provider();
    rustls::crypto::verify_tls12_signature(
        message,
        cert,
        dss,
        &provider.signature_verification_algorithms,
    )
}

/// Server-side verifier for client certificates: mTLS is mandatory,
/// any well-formed Ed25519 certificate is accepted (TOFU decision
/// happens at the prepare gate using the recorded fingerprint).
#[derive(Debug)]
struct PinningClientCertVerifier {
    recorder: Arc<Mutex<Option<String>>>,
}

impl rustls::server::danger::ClientCertVerifier for PinningClientCertVerifier {
    fn client_auth_mandatory(&self) -> bool {
        true
    }

    fn root_hint_subjects(&self) -> &[rustls::DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<rustls::server::danger::ClientCertVerified, rustls::Error> {
        if end_entity.is_empty() || ed25519_pubkey_from_cert(end_entity).is_none() {
            return Err(bad_encoding());
        }
        record_fp(&self.recorder, fingerprint_of_cert(end_entity));
        Ok(rustls::server::danger::ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        delegate_verify_tls12(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        delegate_verify_tls13(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        vec![rustls::SignatureScheme::ED25519]
    }
}

/// Client-side verifier for server certificates: records the actual
/// fingerprint and, when an expected fingerprint is supplied,
/// constant-time compares it against the pin.
#[derive(Debug)]
struct PinningServerCertVerifier {
    expected_fp: Option<String>,
    recorder: Arc<Mutex<Option<String>>>,
}

impl rustls::client::danger::ServerCertVerifier for PinningServerCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        if end_entity.is_empty() || ed25519_pubkey_from_cert(end_entity).is_none() {
            return Err(bad_encoding());
        }
        let actual = fingerprint_of_cert(end_entity);
        record_fp(&self.recorder, actual.clone());
        if let Some(expected) = &self.expected_fp {
            let matches: bool = expected.as_bytes().ct_eq(actual.as_bytes()).into();
            if !matches {
                return Err(rustls::Error::InvalidCertificate(
                    rustls::CertificateError::Other(rustls::OtherError(Arc::from(Box::from(
                        "pinned fingerprint mismatch",
                    )))),
                ));
            }
        }
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        delegate_verify_tls12(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        delegate_verify_tls13(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        vec![rustls::SignatureScheme::ED25519]
    }
}

#[allow(deprecated)] // ring::default_provider: classical-only provider is intentional (pinned)
fn ring_provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// mTLS server config: TLS 1.3 only, ALPN `easytransfer/v1`, client
/// certificate mandatory. The authenticated client fingerprint
/// (`hex(SHA256(cert DER))`) is written into `recorder` during the
/// handshake.
pub fn server_config(
    identity: &Identity,
    recorder: Arc<Mutex<Option<String>>>,
) -> anyhow::Result<rustls::ServerConfig> {
    let (cert_der, key_der) = identity.cert_and_key_der();
    let verifier = Arc::new(PinningClientCertVerifier { recorder });
    let mut config = rustls::ServerConfig::builder_with_provider(ring_provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .context("configuring TLS 1.3 server versions")?
        .with_client_cert_verifier(verifier)
        .with_single_cert(
            vec![CertificateDer::from(cert_der)],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der)),
        )
        .context("loading server certificate/key")?;
    config.alpn_protocols = vec![ALPN.to_vec()];
    Ok(config)
}

/// mTLS client config: TLS 1.3 only, ALPN `easytransfer/v1`, presents
/// `identity` as the client certificate. If `expected_fp` is given,
/// the server certificate fingerprint must match it exactly
/// (constant-time compare); the actual fingerprint is always written
/// into `recorder`. Session resumption persistence is disabled.
pub fn client_config(
    identity: &Identity,
    expected_fp: Option<&str>,
    recorder: Arc<Mutex<Option<String>>>,
) -> anyhow::Result<rustls::ClientConfig> {
    let (cert_der, key_der) = identity.cert_and_key_der();
    let verifier = Arc::new(PinningServerCertVerifier {
        expected_fp: expected_fp.map(|s| s.to_ascii_lowercase()),
        recorder,
    });
    let mut config = rustls::ClientConfig::builder_with_provider(ring_provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .context("configuring TLS 1.3 client versions")?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_auth_cert(
            vec![CertificateDer::from(cert_der)],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der)),
        )
        .context("loading client certificate/key")?;
    config.alpn_protocols = vec![ALPN.to_vec()];
    config.resumption = rustls::client::Resumption::disabled();
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("et-crypto-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn identity_persists_across_loads() {
        let dir = test_dir("persist");
        let a = Identity::load_or_create(&dir).unwrap();
        let b = Identity::load_or_create(&dir).unwrap();
        assert_eq!(a.fingerprint(), b.fingerprint());
        assert_eq!(a.device_id(), b.device_id());
        assert_eq!(a.cert_der(), b.cert_der());
        assert_eq!(a.fingerprint().len(), 64);
        assert!(a
            .fingerprint()
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert!(!a.device_id().contains(['+', '/', '=']));

        // Cert parses: well-formed DER SEQUENCE with our Ed25519 SPKI,
        // and the SPKI pubkey hashes to device_id.
        let pubkey = ed25519_pubkey_from_cert(a.cert_der()).expect("cert SPKI parses as Ed25519");
        assert_eq!(b64url_no_pad(&Sha256::digest(pubkey)), a.device_id());
        assert_eq!(fingerprint_of_cert(a.cert_der()), a.fingerprint());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_identity_fails_closed() {
        let dir = test_dir("corrupt");
        std::fs::write(dir.join(IDENTITY_FILE), b"garbage-not-an-identity").unwrap();
        assert!(Identity::load_or_create(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trust_store_roundtrip_and_replace() {
        let dir = test_dir("trust");
        let mut store = TrustStore::load(&dir).unwrap();
        assert!(!store.is_trusted("abc123"));
        store.trust("abc123", "Phone", "qr").unwrap();
        assert!(store.is_trusted("abc123"));
        assert_eq!(store.list().len(), 1);
        assert_eq!(store.list()[0].alias, "Phone");
        assert_eq!(store.list()[0].source, "qr");
        assert!(store.list()[0].first_seen > 0);

        store.trust("abc123", "Phone 2", "manual").unwrap();
        assert_eq!(store.list().len(), 1);
        assert_eq!(store.list()[0].alias, "Phone 2");

        let reloaded = TrustStore::load(&dir).unwrap();
        assert!(reloaded.is_trusted("abc123"));
        assert_eq!(reloaded.list()[0].alias, "Phone 2");

        // Corrupt file loads as empty rather than erroring.
        std::fs::write(dir.join(TRUST_FILE), b"{not json").unwrap();
        let empty = TrustStore::load(&dir).unwrap();
        assert!(empty.list().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
