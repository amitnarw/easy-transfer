//! Headless EasyTransfer CLI — the P0 gate vehicle (docs/12-roadmap.md).
//!
//!   easy-transfer serve [--dir DIR] [--port N] [--ip IP] [--signaling URL [--wan-room HEX32] [--wan-secret HEX32]]
//!   easy-transfer send <FILE>... --to IP:PORT [--chunk-size BYTES] [--sweep] [--expect-fp FP] [--signaling URL --wan-room HEX32 --wan-secret HEX32] [--direct]
//!   --direct (serve/send with --signaling): after PAKE pairing, try a direct
//!   P2P (iroh) connection between the devices; fall back to the tunnel.
//!   --browser (send with --signaling): browser-peer mode — no inner mTLS
//!   after PAKE (browsers cannot terminate TLS); conflicts with --direct
//!   and --expect-fp; pin the browser peer with --expect-device instead.
//!   easy-transfer hash <FILE>

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use transfer_core::protocol::{CHUNK_SIZE, DEFAULT_PORT};

fn usage() -> ! {
    eprintln!(
        "EasyTransfer CLI (P0)\n\n\
         USAGE:\n  \
         easy-transfer serve [--dir DIR] [--port N] [--ip IP] [--signaling URL [--wan-room HEX32] [--wan-secret HEX32]]\n  \
         easy-transfer send <FILE>... --to IP:PORT [--chunk-size BYTES] [--sweep] [--expect-fp FP] [--signaling URL --wan-room HEX32 --wan-secret HEX32 [--direct | --browser [--expect-device DEVICE_ID]]]\n  \
         easy-transfer hash <FILE>\n\n\
         --sweep (send only, no value): if --to is absent, sweep the local\n\
         subnet for a receiver and send to the first peer found.\n\
         --expect-fp FP (send only): pin the peer's TLS certificate\n\
         fingerprint; the transfer is rejected if it differs. Default is\n\
         TOFU (accept any peer certificate). Required for WAN send\n\
         (except with --browser; see --expect-device). Conflicts with\n\
         --browser.\n\
         --browser (send only, no value): browser-peer mode for a JS\n\
         browser receiver — after PAKE confirmation, send directly over\n\
         the AEAD tunnel plaintext with no inner mTLS/TLS handshake\n\
         (browsers cannot terminate TLS). Requires --signaling (with\n\
         --wan-room/--wan-secret as for WAN send); conflicts with\n\
         --direct and with --expect-fp.\n\
         --expect-device DEVICE_ID (send only, requires --browser): pin\n\
         the browser peer's device_id (the PAKE/server-asserted identity\n\
         replacing cert-fingerprint pinning); the send is rejected before\n\
         PAKE if it differs. Default is TOFU (accept the\n\
         PAKE-authenticated peer).\n\
         --signaling URL (serve/send): WAN mode instead of LAN — relay\n\
         via the signaling server at URL (e.g. ws://127.0.0.1:8787/v1/ws).\n\
         --wan-room HEX32 / --wan-secret HEX32 (serve/send): 32-hex-char\n\
         (16-byte) room id and pairing secret. On serve, omitted values\n\
         are generated and printed; on send, both are required.\n\
         Data dir (identity + trust store): $ET_DATA_DIR if set, else\n\
         %LOCALAPPDATA%\\EasyTransfer on Windows, else\n\
         $XDG_DATA_HOME/easy-transfer or ~/.local/share/easy-transfer.\n\
         Resume: kill serve mid-transfer, restart it, re-run send —\n\
         only missing chunks are re-sent. Verify speed vs `iperf3`."
    );
    std::process::exit(2);
}

/// Identity/trust-store directory: `$ET_DATA_DIR`, else the platform
/// default (`%LOCALAPPDATA%\EasyTransfer` on Windows, else
/// `$XDG_DATA_HOME/easy-transfer` or `~/.local/share/easy-transfer`).
fn data_dir() -> PathBuf {
    if let Ok(v) = std::env::var("ET_DATA_DIR") {
        if !v.trim().is_empty() {
            return PathBuf::from(v);
        }
    }
    if cfg!(windows) {
        if let Ok(v) = std::env::var("LOCALAPPDATA") {
            if !v.trim().is_empty() {
                return PathBuf::from(v).join("EasyTransfer");
            }
        }
        if let Ok(v) = std::env::var("USERPROFILE") {
            if !v.trim().is_empty() {
                return PathBuf::from(v)
                    .join("AppData")
                    .join("Local")
                    .join("EasyTransfer");
            }
        }
    } else {
        if let Ok(v) = std::env::var("XDG_DATA_HOME") {
            if !v.trim().is_empty() {
                return PathBuf::from(v).join("easy-transfer");
            }
        }
        if let Ok(v) = std::env::var("HOME") {
            if !v.trim().is_empty() {
                return PathBuf::from(v)
                    .join(".local")
                    .join("share")
                    .join("easy-transfer");
            }
        }
    }
    PathBuf::from(".easy-transfer")
}

fn load_identity() -> anyhow::Result<transfer_core::crypto::Identity> {
    transfer_core::crypto::Identity::load_or_create(&data_dir())
}

fn opt(args: &[String], name: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == name)
        .map(|w| w[1].clone())
}

/// Lowercase hex encoding (no separators).
fn to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Parse a 32-hex-char (16-byte) flag value (WAN room/secret).
fn parse_hex_16(s: &str, flag: &str) -> Result<[u8; 16], String> {
    let bytes = s.as_bytes();
    if bytes.len() != 32 {
        return Err(format!(
            "{flag} expects 32 hex chars (16 bytes), got {} chars",
            bytes.len()
        ));
    }
    let mut out = [0u8; 16];
    for i in 0..16 {
        let hi = (bytes[i * 2] as char)
            .to_digit(16)
            .ok_or_else(|| format!("{flag} is not valid hex: {s:?}"))?;
        let lo = (bytes[i * 2 + 1] as char)
            .to_digit(16)
            .ok_or_else(|| format!("{flag} is not valid hex: {s:?}"))?;
        out[i] = ((hi << 4) | lo) as u8;
    }
    Ok(out)
}

/// `opt` + `parse_hex_16` for `--wan-room`/`--wan-secret`: exit with
/// usage on a malformed value. `None` when the flag is absent.
fn opt_hex_16(args: &[String], flag: &str) -> Option<[u8; 16]> {
    let value = opt(args, flag)?;
    match parse_hex_16(&value, flag) {
        Ok(v) => Some(v),
        Err(e) => {
            eprintln!("error: {e}\n");
            usage();
        }
    }
}

/// Install a tracing subscriber when `ET_DEBUG_WAN=1`, filtered to the
/// P2P stack so iroh's dial/relay decisions are visible in stderr
/// without drowning the log in quinn/tokio chatter (docs/15 trials).
fn init_tracing() {
    if !std::env::var("ET_DEBUG_WAN")
        .map(|v| v == "1")
        .unwrap_or(false)
    {
        return;
    }
    use tracing_subscriber::filter::{LevelFilter, Targets};
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    let filter = Targets::new()
        .with_target("iroh", LevelFilter::DEBUG)
        .with_target("iroh_relay", LevelFilter::DEBUG)
        .with_target("iroh_dns", LevelFilter::DEBUG)
        .with_target("noq", LevelFilter::DEBUG)
        .with_target("noq_proto", LevelFilter::DEBUG)
        .with_default(LevelFilter::WARN);
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .try_init();
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_tracing();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        usage();
    }
    match args[0].as_str() {
        "serve" => {
            let dir = opt(&args, "--dir")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            let port: u16 = opt(&args, "--port")
                .and_then(|v| v.parse().ok())
                .unwrap_or(DEFAULT_PORT);
            let ip_override = opt(&args, "--ip");
            // Device identity (TLS cert + trust store) persisted in the
            // data dir; created on first run.
            let identity = load_identity()?;
            let fingerprint = identity.fingerprint().to_string();
            let device_id = identity.device_id().to_string();
            let alias = std::env::var("COMPUTERNAME")
                .or_else(|_| std::env::var("HOSTNAME"))
                .unwrap_or_else(|_| "desktop".to_string());
            // WAN mode (`--signaling URL`) replaces the LAN listener +
            // discovery below: register in a room on the signaling
            // server and loop one-shot WAN receives (250 ms pause,
            // log-and-continue on error — same resilience as LAN).
            if let Some(signaling_url) = opt(&args, "--signaling") {
                let room_flag = opt_hex_16(&args, "--wan-room");
                let secret_flag = opt_hex_16(&args, "--wan-secret");
                let (room, secret) = match (room_flag, secret_flag) {
                    (Some(room), Some(secret)) => (room, secret),
                    (Some(room), None) => (room, transfer_core::transfer::new_room_secret().1),
                    (None, Some(secret)) => (transfer_core::transfer::new_room_secret().0, secret),
                    (None, None) => transfer_core::transfer::new_room_secret(),
                };
                eprintln!(
                    "[easy-transfer] WAN room {}",
                    transfer_core::transfer::room_id_hex(&room)
                );
                eprintln!("[easy-transfer] WAN secret {}", to_hex(&secret));
                eprintln!("[easy-transfer] device fingerprint {fingerprint}");
                let cancel = transfer_core::transfer::new_cancel_token();
                let progress: Option<transfer_core::transfer::ProgressCallback> = None;
                // `None` prepare = auto-accept, same as LAN serve.
                let prepare_auto_accept: Option<transfer_core::transfer::PrepareCallback> = None;
                let direct = args.iter().any(|a| a == "--direct");
                loop {
                    let attempt = if direct {
                        transfer_core::transfer::serve_direct_once(
                            dir.clone(),
                            &signaling_url,
                            &room,
                            &secret,
                            &identity,
                            "desktop",
                            &alias,
                            &cancel,
                            &progress,
                            &prepare_auto_accept,
                        )
                        .await
                    } else {
                        transfer_core::transfer::serve_wan_once(
                        dir.clone(),
                        &signaling_url,
                        &room,
                        &secret,
                        &identity,
                        "desktop",
                        &alias,
                        &cancel,
                        &progress,
                        &prepare_auto_accept,
                        )
                        .await
                    };
                    match attempt {
                        Ok(()) => eprintln!("[easy-transfer] transfer complete"),
                        Err(e) => {
                            eprintln!(
                                "[easy-transfer] transfer interrupted: {e:#} \
                                 (resume by re-running send; listening again)"
                            );
                            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                        }
                    }
                }
            }
            eprintln!("[easy-transfer] device fingerprint {fingerprint}");
            // LAN discovery alongside the receiver: peers (phone app, other
            // CLIs) see us via multicast, and we log peers we see.
            let token = transfer_core::transfer::new_cancel_token();
            let discovery_alias = alias.clone();
            let discovery_fingerprint = fingerprint.clone();
            tokio::spawn(async move {
                let _ = transfer_core::discovery::discovery_loop(
                    discovery_alias,
                    discovery_fingerprint,
                    "desktop".to_string(),
                    &token,
                    &None,
                )
                .await;
            });
            // mDNS registration + browsing alongside multicast. Both are
            // best-effort: failures must never prevent serve() from running.
            match transfer_core::discovery::mdns_register(&alias, &fingerprint, "desktop", port) {
                Ok(reg) => {
                    eprintln!("[easy-transfer] mDNS registered as {alias} on port {port}");
                    // Keep reg alive for process lifetime: leak it via
                    // mem::forget — the serve future runs to process end.
                    std::mem::forget(reg);
                }
                Err(e) => {
                    eprintln!("[easy-transfer] mDNS register failed (continuing): {e:#}")
                }
            }
            let mdns_token = transfer_core::transfer::new_cancel_token();
            tokio::task::spawn_blocking(move || {
                if let Err(e) =
                    transfer_core::discovery::mdns_browse_blocking(&mdns_token, &None)
                {
                    eprintln!("[easy-transfer] mDNS browse failed (continuing): {e:#}");
                }
            });
            // QR pairing payload on stdout (logs stay on stderr so the QR
            // stays clean/scannable). Best-effort: never fail serve.
            let ip = ip_override.unwrap_or_else(transfer_core::discovery::local_ipv4);
            let payload = transfer_core::discovery::QrPayload {
                v: 1,
                name: alias.clone(),
                ip,
                port,
                fp: fingerprint.clone(),
                did: device_id.clone(),
                pk: None,
            };
            match serde_json::to_string(&payload) {
                Ok(json) => {
                    println!("qr-payload: {json}");
                    match qrcode::QrCode::new(json.as_bytes()) {
                        Ok(code) => {
                            let rendered =
                                code.render::<qrcode::render::unicode::Dense1x2>()
                                    .dark_color(qrcode::render::unicode::Dense1x2::Dark)
                                    .light_color(qrcode::render::unicode::Dense1x2::Light)
                                    .quiet_zone(true)
                                    .build();
                            println!("{rendered}");
                        }
                        Err(e) => {
                            eprintln!("[easy-transfer] qr render failed: {e}");
                        }
                    }
                }
                Err(e) => {
                    eprintln!("[easy-transfer] qr payload serialize failed: {e}");
                }
            }
            // The engine only offers one-shot receives: loop, logging
            // and continuing past interrupted transfers (partials
            // persist for resume), like the old accept loop did.
            let serve_token = transfer_core::transfer::new_cancel_token();
            loop {
                match transfer_core::transfer::serve_once_with(
                    dir.clone(),
                    port,
                    &identity,
                    &serve_token,
                    &None,
                    &None,
                )
                .await
                {
                    Ok(()) => eprintln!("[easy-transfer] transfer complete"),
                    Err(e) => {
                        eprintln!(
                            "[easy-transfer] transfer interrupted: {e:#} \
                             (resume by re-running send; listening again)"
                        );
                        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                    }
                }
            }
        }
        "send" => {
            let chunk_size: u64 = opt(&args, "--chunk-size")
                .and_then(|v| v.parse().ok())
                .unwrap_or(CHUNK_SIZE);
            let mut files: Vec<PathBuf> = Vec::new();
            let mut sweep = false;
            let mut direct = false;
            let mut browser = false;
            let mut i = 1;
            while i < args.len() {
                let a = &args[i];
                if a == "--to"
                    || a == "--chunk-size"
                    || a == "--expect-fp"
                    || a == "--expect-device"
                    || a == "--signaling"
                    || a == "--wan-room"
                    || a == "--wan-secret"
                {
                    i += 2;
                    continue;
                }
                if a == "--sweep" {
                    sweep = true;
                    i += 1;
                    continue;
                }
                if a == "--direct" {
                    direct = true;
                    i += 1;
                    continue;
                }
                if a == "--browser" {
                    browser = true;
                    i += 1;
                    continue;
                }
                if a.starts_with("--") {
                    eprintln!("unknown flag {a}");
                    usage();
                }
                files.push(PathBuf::from(a));
                i += 1;
            }
            if files.is_empty() {
                eprintln!("error: at least one FILE is required\n");
                usage();
            }
            // Browser-peer mode (`--browser`, send only): no inner TLS
            // after PAKE, so it is a WAN-signaling mode only and cannot
            // combine with the direct transport or cert-fingerprint
            // pinning (device_id pinning via --expect-device replaces
            // --expect-fp there).
            let expect_device = opt(&args, "--expect-device");
            if browser && direct {
                eprintln!("error: --browser conflicts with --direct\n");
                usage();
            }
            if browser && opt(&args, "--expect-fp").is_some() {
                eprintln!(
                    "error: --browser conflicts with --expect-fp \
                     (use --expect-device <device_id> to pin the browser peer)\n"
                );
                usage();
            }
            if browser && opt(&args, "--signaling").is_none() {
                eprintln!(
                    "error: --browser requires --signaling <URL> \
                     (with --wan-room and --wan-secret, as for WAN send)\n"
                );
                usage();
            }
            if !browser && expect_device.is_some() {
                eprintln!("error: --expect-device requires --browser\n");
                usage();
            }
            // Device identity (TLS cert) persisted in the data dir;
            // created on first run. Also our discovery/sweep fingerprint.
            let identity = load_identity()?;
            let expected_fingerprint = opt(&args, "--expect-fp");
            // WAN send (`--signaling URL`) replaces the LAN dial/sweep:
            // join the room on the signaling server instead. Room and
            // secret are required. For non-browser WAN the expected
            // host fingerprint is required too (no LAN-style TOFU over
            // WAN); with `--browser` there is no certificate, so
            // `--expect-device` (validated above) is the optional pin
            // and `--expect-fp` is absent.
            let wan: Option<(String, [u8; 16], [u8; 16], Option<String>)> =
                opt(&args, "--signaling").map(|signaling_url| {
                    let expect_fp = if browser {
                        None
                    } else {
                        match expected_fingerprint.clone() {
                            Some(fp) => Some(fp),
                            None => {
                                eprintln!(
                                    "error: WAN send requires --expect-fp <host fingerprint>\n"
                                );
                                usage();
                            }
                        }
                    };
                    let room = match opt_hex_16(&args, "--wan-room") {
                        Some(room) => room,
                        None => {
                            eprintln!(
                                "error: WAN send requires --wan-room <32-hex-char room id>\n"
                            );
                            usage();
                        }
                    };
                    let secret = match opt_hex_16(&args, "--wan-secret") {
                        Some(secret) => secret,
                        None => {
                            eprintln!(
                                "error: WAN send requires --wan-secret <32-hex-char secret>\n"
                            );
                            usage();
                        }
                    };
                    (signaling_url, room, secret, expect_fp)
                });
            // --to wins over --sweep; --to is only required when --sweep
            // is absent (and always absent in WAN mode).
            let to = match opt(&args, "--to") {
                Some(to) => to,
                None if sweep && wan.is_none() => {
                    let sweep_fp = identity.fingerprint().to_string();
                    let peers: Arc<Mutex<Vec<transfer_core::discovery::PeerInfo>>> =
                        Arc::new(Mutex::new(Vec::new()));
                    let peers_cb = Arc::clone(&peers);
                    let on_peer: Option<transfer_core::discovery::PeerCallback> = Some(
                        Arc::new(move |peer: transfer_core::discovery::PeerInfo| {
                            eprintln!(
                                "[easy-transfer] sweep found {} at {}:{}",
                                peer.announce.alias, peer.ip, peer.announce.port
                            );
                            if let Ok(mut guard) = peers_cb.lock() {
                                guard.push(peer);
                            }
                        }),
                    );
                    let cancel = transfer_core::transfer::new_cancel_token();
                    if let Err(e) = transfer_core::discovery::sweep_subnet(
                        &cancel,
                        &on_peer,
                        &sweep_fp,
                    )
                    .await
                    {
                        anyhow::bail!("subnet sweep failed: {e:#}");
                    }
                    drop(on_peer);
                    let first = {
                        let guard = peers
                            .lock()
                            .map_err(|_| anyhow::anyhow!("sweep peer list lock poisoned"))?;
                        guard.first().cloned()
                    };
                    match first {
                        Some(peer) => {
                            eprintln!(
                                "[easy-transfer] sweep using {} at {}:{}",
                                peer.announce.alias, peer.ip, peer.announce.port
                            );
                            format!("{}:{}", peer.ip, peer.announce.port)
                        }
                        None => {
                            anyhow::bail!(
                                "sweep found no peers (is a receiver running with serve?)"
                            );
                        }
                    }
                }
                // WAN mode needs no LAN address: `to` stays empty and
                // the send below goes through signaling instead.
                None if wan.is_some() => String::new(),
                None => {
                    eprintln!("error: --to IP:PORT is required (or pass --sweep)\n");
                    usage();
                }
            };
            let t0 = std::time::Instant::now();
            let alias = std::env::var("COMPUTERNAME")
                .or_else(|_| std::env::var("HOSTNAME"))
                .unwrap_or_else(|_| "desktop".to_string());
            let stats = if let Some((signaling_url, room, secret, expect_fp)) = wan {
                if browser {
                    // No inner TLS: --expect-device (if given) pins the
                    // browser peer before PAKE; absent = TOFU.
                    transfer_core::transfer::send_files_wan_browser(
                        &files,
                        &signaling_url,
                        &room,
                        &secret,
                        &identity,
                        "desktop",
                        &alias,
                        expect_device.as_deref(),
                        chunk_size,
                        &transfer_core::transfer::new_cancel_token(),
                        &None,
                    )
                    .await?
                } else if direct {
                    transfer_core::transfer::send_files_direct(
                        &files,
                        &signaling_url,
                        &room,
                        &secret,
                        &identity,
                        "desktop",
                        &alias,
                        expect_fp.as_deref(),
                        chunk_size,
                        &transfer_core::transfer::new_cancel_token(),
                        &None,
                    )
                    .await?
                } else {
                    transfer_core::transfer::send_files_wan(
                    &files,
                    &signaling_url,
                    &room,
                    &secret,
                    &identity,
                    "desktop",
                    &alias,
                    expect_fp.as_deref(),
                    chunk_size,
                    &transfer_core::transfer::new_cancel_token(),
                    &None,
                )
                .await?
                }
            } else {
                transfer_core::transfer::send_files_with(
                    &files,
                    &to,
                    &identity,
                    expected_fingerprint.as_deref(),
                    chunk_size,
                    &transfer_core::transfer::new_cancel_token(),
                    &None,
                    &alias,
                )
                .await?
            };
            if browser {
                // Browser mode has no certificate:
                // `peer_fingerprint` carries the peer device_id.
                eprintln!(
                    "[easy-transfer] peer device_id {}",
                    stats.peer_fingerprint
                );
            } else {
                eprintln!(
                    "[easy-transfer] peer fingerprint {}",
                    stats.peer_fingerprint
                );
            }
            let secs = t0.elapsed().as_secs_f64();
            let mbps = if secs > 0.0 {
                stats.bytes_sent as f64 / secs / 1_000_000.0
            } else {
                0.0
            };
            eprintln!(
                "[easy-transfer] done: {} file(s), {} bytes sent ({} chunks), \
                 {} chunks skipped via resume, {:.1} MB/s wire throughput in {:.2}s",
                stats.files,
                stats.bytes_sent,
                stats.chunks_sent,
                stats.chunks_skipped_resume,
                mbps,
                secs
            );
            Ok(())
        }
        "hash" => {
            let file = args.get(1).unwrap_or_else(|| usage());
            let h = transfer_core::hash::hash_file(&PathBuf::from(file))?;
            println!("{h}  {file}");
            Ok(())
        }
        _ => usage(),
    }
}
