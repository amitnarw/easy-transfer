//! Headless EasyTransfer CLI — the P0 gate vehicle (docs/12-roadmap.md).
//!
//!   easy-transfer serve [--dir DIR] [--port N] [--ip IP]
//!   easy-transfer send <FILE>... --to IP:PORT [--chunk-size BYTES] [--sweep]
//!   easy-transfer hash <FILE>

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use transfer_core::protocol::{CHUNK_SIZE, DEFAULT_PORT};

fn usage() -> ! {
    eprintln!(
        "EasyTransfer CLI (P0)\n\n\
         USAGE:\n  \
         easy-transfer serve [--dir DIR] [--port N] [--ip IP]\n  \
         easy-transfer send <FILE>... --to IP:PORT [--chunk-size BYTES] [--sweep]\n  \
         easy-transfer hash <FILE>\n\n\
         --sweep (send only, no value): if --to is absent, sweep the local\n\
         subnet for a receiver and send to the first peer found.\n\
         Resume: kill serve mid-transfer, restart it, re-run send —\n\
         only missing chunks are re-sent. Verify speed vs `iperf3`."
    );
    std::process::exit(2);
}

fn opt(args: &[String], name: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == name)
        .map(|w| w[1].clone())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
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
            // LAN discovery alongside the receiver: peers (phone app, other
            // CLIs) see us via multicast, and we log peers we see.
            let alias = std::env::var("COMPUTERNAME")
                .or_else(|_| std::env::var("HOSTNAME"))
                .unwrap_or_else(|_| "desktop".to_string());
            let fingerprint = transfer_core::discovery::fingerprint_for(&alias, port);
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
                did: fingerprint.clone(),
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
            transfer_core::transfer::serve(dir, port).await
        }
        "send" => {
            let chunk_size: u64 = opt(&args, "--chunk-size")
                .and_then(|v| v.parse().ok())
                .unwrap_or(CHUNK_SIZE);
            let mut files: Vec<PathBuf> = Vec::new();
            let mut sweep = false;
            let mut i = 1;
            while i < args.len() {
                let a = &args[i];
                if a == "--to" || a == "--chunk-size" {
                    i += 2;
                    continue;
                }
                if a == "--sweep" {
                    sweep = true;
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
            // --to wins over --sweep; --to is only required when --sweep
            // is absent.
            let to = match opt(&args, "--to") {
                Some(to) => to,
                None if sweep => {
                    let sweep_alias = std::env::var("COMPUTERNAME")
                        .or_else(|_| std::env::var("HOSTNAME"))
                        .unwrap_or_else(|_| "desktop".to_string());
                    let sweep_fp =
                        transfer_core::discovery::fingerprint_for(&sweep_alias, DEFAULT_PORT);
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
                None => {
                    eprintln!("error: --to IP:PORT is required (or pass --sweep)\n");
                    usage();
                }
            };
            let t0 = std::time::Instant::now();
            let alias = std::env::var("COMPUTERNAME")
                .or_else(|_| std::env::var("HOSTNAME"))
                .unwrap_or_else(|_| "desktop".to_string());
            let fingerprint = transfer_core::discovery::fingerprint_for(&alias, DEFAULT_PORT);
            let stats = transfer_core::transfer::send_files_with(
                &files,
                &to,
                chunk_size,
                &transfer_core::transfer::new_cancel_token(),
                &None,
                &alias,
                fingerprint,
            )
            .await?;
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
