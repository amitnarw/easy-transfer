//! P3 Phase 3 spike (docs/15): raw iroh 1.7.0 (tls-ring) bulk stream
//! transfer between two processes, with connection path-event logging.
//! This validates the iroh API surface, identity bridging
//! (`SecretKey::from_bytes` takes exactly our 32-byte Ed25519 seed),
//! discovery via `presets::N0`, and whether the selected path goes
//! direct or stays on a relay. It is NOT product code (no engine
//! framing, no mTLS overlay — that is the integration increment).
//!
//! Usage:
//!   iroh-spike serve <seed_byte> <out_file> <addr_file>
//!   iroh-spike send  <seed_byte> <endpoint_id> <in_file>

use std::path::PathBuf;
use std::time::Instant;

use anyhow::{bail, Context, Result};
use futures_util::StreamExt;
use iroh::{
    endpoint::presets,
    Endpoint, SecretKey,
};
use tokio::io::AsyncWriteExt;

const ALPN: &[u8] = b"et-iroh-spike/1";

fn seed_key(byte: u8) -> SecretKey {
    // Exactly the shape of the planned identity bridge:
    // transfer-core's persisted Ed25519 seed -> iroh SecretKey.
    SecretKey::from_bytes(&[byte; 32])
}

async fn bind_endpoint(seed_byte: u8) -> Result<Endpoint> {
    let endpoint = Endpoint::builder(presets::N0)
        .secret_key(seed_key(seed_byte))
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .context("bind endpoint")?;
    eprintln!("endpoint id: {}", endpoint.id());
    let t0 = Instant::now();
    endpoint.online().await;
    eprintln!("[{:.1}s] online; addr: {:?}", t0.elapsed().as_secs_f64(), endpoint.addr());
    Ok(endpoint)
}

fn spawn_path_watcher(conn: iroh::endpoint::Connection, label: &str) {
    let label = label.to_string();
    tokio::spawn(async move {
        let t0 = Instant::now();
        let mut events = conn.path_events();
        while let Some(event) = events.next().await {
            eprintln!(
                "[{label} {:6.1}s] PATH_EVENT {:?}",
                t0.elapsed().as_secs_f64(),
                event
            );
        }
        eprintln!(
            "[{label} {:6.1}s] PATH_EVENTS_END final_paths={:?}",
            t0.elapsed().as_secs_f64(),
            conn.paths()
        );
    });
}

async fn serve(seed_byte: u8, out_file: PathBuf, addr_file: PathBuf) -> Result<()> {
    let endpoint = bind_endpoint(seed_byte).await?;
    tokio::fs::write(&addr_file, format!("{}", endpoint.id()))
        .await
        .context("write addr file")?;
    eprintln!("serve: listening, id written to {}", addr_file.display());

    let incoming = endpoint
        .accept()
        .await
        .context("endpoint closed before any connection")?;
    let accepting = incoming.accept().context("accept() refused connection")?;
    let conn = accepting.await.context("accept connection")?;
    eprintln!("accepted connection from {}", conn.remote_id());
    spawn_path_watcher(conn.clone(), "serve");

    let (_send, mut recv) = conn.accept_bi().await.context("accept_bi")?;
    let mut file = tokio::fs::File::create(&out_file)
        .await
        .context("create out file")?;
    let t0 = Instant::now();
    let n = tokio::io::copy(&mut recv, &mut file)
        .await
        .context("copy stream to file")?;
    file.flush().await?;
    let secs = t0.elapsed().as_secs_f64();
    println!(
        "SERVE_DONE bytes={n} secs={secs:.2} MBps={:.2}",
        n as f64 / secs / 1_000_000.0
    );
    // Give the path watcher a moment to drain final events.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    conn.close(0u32.into(), b"done");
    endpoint.close().await;
    Ok(())
}

async fn send(seed_byte: u8, peer: &str, in_file: PathBuf) -> Result<()> {
    let endpoint = bind_endpoint(seed_byte).await?;
    let peer_id: iroh::EndpointId = peer
        .trim()
        .parse()
        .with_context(|| format!("parse endpoint id {peer:?}"))?;
    let t_conn = Instant::now();
    let conn = endpoint
        .connect(peer_id, ALPN)
        .await
        .context("connect to peer")?;
    eprintln!(
        "[send {:6.1}s] connected to {}",
        t_conn.elapsed().as_secs_f64(),
        conn.remote_id()
    );
    spawn_path_watcher(conn.clone(), "send");

    let (mut send_stream, mut recv_stream) = conn.open_bi().await.context("open_bi")?;
    let mut file = tokio::fs::File::open(&in_file)
        .await
        .context("open in file")?;
    let t0 = Instant::now();
    let n = tokio::io::copy(&mut file, &mut send_stream)
        .await
        .context("copy file to stream")?;
    send_stream.finish().context("finish send stream")?;
    let secs = t0.elapsed().as_secs_f64();
    println!(
        "SEND_DONE bytes={n} secs={secs:.2} MBps={:.2}",
        n as f64 / secs / 1_000_000.0
    );
    let _ = &mut recv_stream;
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    conn.close(0u32.into(), b"done");
    endpoint.close().await;
    Ok(())
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("serve") if args.len() == 5 => {
            let seed: u8 = args[2].parse().context("seed byte")?;
            serve(seed, PathBuf::from(&args[3]), PathBuf::from(&args[4])).await
        }
        Some("send") if args.len() == 5 => {
            let seed: u8 = args[2].parse().context("seed byte")?;
            send(seed, &args[3], PathBuf::from(&args[4])).await
        }
        _ => bail!(
            "usage: iroh-spike serve <seed_byte> <out_file> <addr_file> | \
             send <seed_byte> <endpoint_id> <in_file>"
        ),
    }
}
